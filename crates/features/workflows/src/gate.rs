use std::collections::BTreeSet;

use tanuki::clock::utc_now;
use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::queries::{
    connection as connections, control as controls, subscription as subscriptions, user as users,
};
use tanuki::schema::workflow::WorkflowStepRun;
use tanuki::services::{Access, Identities};

use crate::events::BlockReason;
use crate::models::WorkflowDefinition;
use crate::results::StepResults;
use crate::schema::WorkflowGraph;
use crate::{queries, triggers};

pub struct RunningWorkflow {
    pub subscription: Subscription,
    pub graph: WorkflowGraph,
    pub title: String,
}

#[derive(Service)]
pub struct WorkflowGate {
    db: Db,
    context: Dep<Context>,
    access: Dep<dyn Access>,
    identities: Dep<dyn Identities>,
    results: Dep<StepResults>,
}

impl WorkflowGate {
    pub async fn find(&self, workflow_id: Uuid) -> Result<Option<RunningWorkflow>> {
        self.load(queries::find_definition(&self.db, workflow_id).await?).await
    }

    pub async fn find_locked(&self, workflow_id: Uuid) -> Result<Option<RunningWorkflow>> {
        self.load(queries::find_locked_definition(&self.db, workflow_id).await?).await
    }

    pub async fn authorize(&self, workflow_id: Uuid, event: &Occurrence) -> Result<Option<RunningWorkflow>> {
        let Some(workflow) = self.find(workflow_id).await? else {
            return Ok(None);
        };

        let subscription = &workflow.subscription;
        let scheduled = triggers::is_direct(event);

        if is_expired(subscription)
            || subscription.event_type != event.name()
            || (!scheduled && triggers::is_internal(event, &self.context.registry))
            || (!scheduled && !triggers::matches(event, subscription)?)
        {
            return Ok(None);
        }

        if let Some(signal) = event.on::<dyn WorkflowSignal>()
            && !self.is_connected(&signal, subscription.bot_id).await?
        {
            return Ok(None);
        }

        let Some(reason) = self.find_trigger_refusal(&workflow, event, scheduled).await? else {
            return Ok(Some(workflow));
        };

        let step =
            WorkflowStepRun { workflow_id, run_id: event.id(), step_id: workflow.graph.trigger().id.clone() };
        self.results.block(step, subscription.bot_id, reason).await?;
        Ok(None)
    }

    pub async fn find_refusal(
        &self,
        workflow: &RunningWorkflow,
        source: Option<Uuid>,
    ) -> Result<Option<BlockReason>> {
        let RunningWorkflow { subscription, graph, .. } = workflow;

        if subscription.created_by_user_id.is_none() {
            return Ok(Some(BlockReason::AccessDenied));
        }
        if is_expired(subscription) {
            return Ok(Some(BlockReason::Expired));
        }

        let bot_ids: BTreeSet<_> = graph.bot_ids().chain([subscription.bot_id]).chain(source).collect();

        for bot_id in &bot_ids {
            let control = controls::find_control(&self.db, *bot_id).await?;

            if control.is_some_and(|control| control.paused) {
                return Ok(Some(BlockReason::BotPaused));
            }
        }

        let bots = queries::list_workflow_bots(&self.db, &Vec::from_iter(bot_ids.iter().copied())).await?;
        let levels = self.access.levels(&bots, subscription.created_by_user_id).await?;
        let needed = if graph.requires_owner() { BotAccessLevel::Owner } else { BotAccessLevel::Edit };
        let allowed = bot_ids.iter().all(|bot_id| levels.get(bot_id).is_some_and(|level| *level >= needed));

        Ok((!allowed).then_some(BlockReason::AccessDenied))
    }

    pub async fn is_connected(&self, signal: &On<dyn WorkflowSignal>, bot_id: Uuid) -> Result<bool> {
        if signal.bot_id() != bot_id {
            return Ok(false);
        }

        let plugin = triggers::source_of(signal.occurrence().kind());
        let assignment = connections::find_bot_connection(&self.db, bot_id, plugin).await?;
        Ok(assignment.is_some_and(|assignment| assignment.version() == *signal.signalled_by()))
    }

    pub async fn is_created_by_admin(&self, subscription: &Subscription) -> Result<bool> {
        let Some(user_id) = subscription.created_by_user_id else {
            return Ok(false);
        };

        let creator = users::find_user(&self.db, user_id).await?;
        Ok(creator.is_some_and(|creator| self.identities.is_admin(&creator)))
    }

    async fn find_trigger_refusal(
        &self,
        workflow: &RunningWorkflow,
        event: &Occurrence,
        scheduled: bool,
    ) -> Result<Option<BlockReason>> {
        let restricted = !scheduled && triggers::requires_admin(event.kind());
        let source = event.acting_bot().filter(|_| !restricted);

        if let Some(reason) = self.find_refusal(workflow, source).await? {
            return Ok(Some(reason));
        }

        let denied = restricted && !self.is_created_by_admin(&workflow.subscription).await?;
        Ok(denied.then_some(BlockReason::AccessDenied))
    }

    async fn load(&self, definition: Option<WorkflowDefinition>) -> Result<Option<RunningWorkflow>> {
        let Some(WorkflowDefinition { subscription_id, title, graph: Some(graph), .. }) = definition else {
            return Ok(None);
        };

        let subscription = subscriptions::find_subscription(&self.db, subscription_id).await?;
        Ok(subscription.map(|subscription| RunningWorkflow { subscription, graph: graph.0, title }))
    }
}

fn is_expired(subscription: &Subscription) -> bool {
    subscription.expires_at.is_some_and(|expires_at| expires_at <= utc_now())
}
