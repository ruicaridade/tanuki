use std::collections::BTreeSet;

use tanuki::event::Draft;
use tanuki::prelude::*;
use tanuki::queries::{bot as bots, control as controls};
use tanuki::schema::subscription::{
    SubscriptionCondition, SubscriptionCreate, SubscriptionFilter, SubscriptionOrigin,
};
use tanuki::schema::workflow::RUN_GRACE;
use tanuki::services::{Access, Author, Subscriptions};
use tanuki_workflows::revisions::{SavedWorkflow, WorkflowRevisions};
use tanuki_workflows::schema::WorkflowGraph;

use crate::answers::Answer;
use crate::events::{
    Incident, MaintenanceChecked, RecoveryEvent, RepairApplied, RepairVerified, ReviewExpired, ReviewStep,
    ReviewTurn, RunHealthy, VerificationInconclusive, WorkflowActivated,
};
use crate::schema::{RunEvidence, Scenario};
use crate::{evidence, queries};

const AUTHOR: &str = "workflows";

#[derive(Service)]
pub struct Reviews {
    db: Db,
    events: EventSink,
    access: Dep<dyn Access>,
    subscriptions: Dep<dyn Subscriptions>,
    revisions: Dep<WorkflowRevisions>,
}

impl Reviews {
    pub async fn find_review(&self, workflow_id: Uuid) -> Result<Option<On<dyn RecoveryEvent>>> {
        let Some(review) = self.find_latest(workflow_id).await? else {
            return Ok(None);
        };

        if review.incident().workflow_id != workflow_id {
            return Ok(Some(review));
        }

        let workflow = self.revisions.find(workflow_id).await?;
        let current =
            workflow.is_some_and(|workflow| workflow.revision_id() == review.incident().revision_id);
        Ok(current.then_some(review))
    }

    pub async fn is_allowed(
        &self,
        bot_id: Uuid,
        user_id: Uuid,
        graph: Option<&WorkflowGraph>,
    ) -> Result<bool> {
        let participants = graph.into_iter().flat_map(|graph| graph.bot_ids()).chain([bot_id]);

        for participant in participants.collect::<BTreeSet<_>>() {
            if controls::find_control(&self.db, participant).await?.is_some_and(|control| control.paused) {
                return Ok(false);
            }
        }

        match bots::find_bot_by_id(&self.db, bot_id).await? {
            Some(bot) => self.access.allows(&bot, Some(user_id), BotAccessLevel::Edit).await,
            None => Ok(false),
        }
    }

    pub async fn find_current(&self, incident: &Incident) -> Result<Option<SavedWorkflow>> {
        let workflow = self.revisions.find_locked(incident.workflow_id).await?.filter(|workflow| {
            workflow.draft == incident.draft
                && workflow.bot_id == incident.bot_id
                && workflow.user_id == Some(incident.user_id)
                && workflow.revision_id() == incident.revision_id
        });

        if workflow.is_none() {
            return Ok(None);
        }

        let allowed = self.is_allowed(incident.bot_id, incident.user_id, incident.original.as_ref()).await?;
        Ok(workflow.filter(|_| allowed))
    }

    pub async fn find_maintained(&self, incident: &Incident) -> Result<Option<SavedWorkflow>> {
        let workflow = self.find_current(incident).await?;

        Ok(workflow.filter(|workflow| {
            let delegated = workflow.revision.as_ref().is_some_and(|revision| {
                revision.delegated
                    && revision.bot_id == incident.bot_id
                    && revision.user_id == incident.user_id
            });

            delegated
                && !workflow.expired()
                && workflow.origin != SubscriptionOrigin::System
                && workflow.graph == incident.original
        }))
    }

    pub async fn is_active(&self, review_id: Uuid, incident: &Incident) -> Result<bool> {
        if self.find_maintained(incident).await?.is_none() {
            return Ok(false);
        }

        Ok(queries::find_recovery(&self.db, incident.workflow_id).await? == Some(review_id))
    }

    pub async fn advance<E: Event + RecoveryEvent>(&self, event: Draft<E>) -> Result {
        let workflow_id = event.body.incident().workflow_id;
        queries::update_recovery(&self.db, workflow_id, event.envelope.id).await?;
        self.events.emit(event).await?;
        Ok(())
    }

    pub async fn replace<E: Event + RecoveryEvent>(&self, workflow_id: Uuid, event: Draft<E>) -> Result {
        queries::update_recovery(&self.db, workflow_id, event.envelope.id).await?;
        self.advance(event).await
    }

    pub async fn forget(&self, workflow_id: Uuid) -> Result {
        let review = self.find_latest(workflow_id).await?;

        match review.filter(|review| review.incident().workflow_id == workflow_id) {
            Some(review) => queries::delete_recovery(&self.db, workflow_id, review.id()).await,
            None => Ok(()),
        }
    }

    pub async fn ask<E: Event + ReviewTurn>(&self, turn: E) -> Result {
        let workflow_id = turn.incident().workflow_id;
        let Some(turn) = self.prepare(turn).await? else {
            return Ok(());
        };

        let expiry = ReviewExpired { workflow_id, review_id: turn.envelope.id };
        self.advance(turn).await?;
        self.events.emit_after(RUN_GRACE.to_std().unwrap_or_default(), expiry).await?;
        Ok(())
    }

    pub async fn prepare<E: Event + ReviewTurn>(&self, turn: E) -> Result<Option<Draft<E>>> {
        let review = turn.review();
        let Some(bot) = bots::find_bot_by_id(&self.db, review.incident.bot_id).await? else {
            return Ok(None);
        };

        let filter = SubscriptionFilter {
            conditions: vec![SubscriptionCondition::equals("route", review.route.as_str())],
            in_conversation: false,
        };
        let subscription = SubscriptionCreate {
            event_type: E::NAME.parse().expect("an event name is a valid event type"),
            filter,
            instruction: None,
            delivery: TurnDelivery::None,
            expires_at: None,
        };
        let author = Author { user_id: Some(review.incident.user_id), ..Author::system(AUTHOR) };
        self.subscriptions.ensure(&bot, subscription, &author).await?;

        let id = review.id;
        Ok(Some(turn.draft().identified(id).isolated()))
    }

    pub async fn find_answered(
        &self,
        event: &On<dyn TurnEvent>,
        answer: &Answer,
    ) -> Result<Option<ReviewStep>> {
        let review_id = event.turn().origin_event_id;
        let source = self.events.get(review_id).await?;
        let Some(mut step) = source.as_ref().and_then(ReviewStep::read) else {
            return Ok(None);
        };

        if !self.is_active(review_id, step.incident_mut()).await? {
            return Ok(None);
        }

        step.incident_mut().cost += answer.cost.unwrap_or_default();
        Ok(Some(step))
    }

    pub async fn find_expired(&self, event: &ReviewExpired) -> Result<Option<ReviewStep>> {
        let review = self.find_review(event.workflow_id).await?;
        let Some(review) = review.filter(|review| review.id() == event.review_id) else {
            return Ok(None);
        };

        let active = self.is_active(review.id(), review.incident()).await?;
        Ok(ReviewStep::read(review.occurrence()).filter(|_| active))
    }

    pub async fn confirm(
        &self,
        review: &On<dyn RecoveryEvent>,
        case: Option<&Scenario>,
        observed: RunEvidence,
        run_id: Uuid,
    ) -> Result {
        let source = review.occurrence();
        let incident = review.incident().clone();
        let exercised = case.is_some_and(|case| {
            !case.outputs.is_empty() && incident.regressions.first().is_none_or(|failed| failed == case)
        });
        let fixed = source.is::<RepairApplied>()
            && incident.baseline_failure.is_some()
            && exercised
            && evidence::confirms(&observed);

        if fixed {
            let verified = RepairVerified { incident, confirmation: Some(observed), run_id };
            return self.advance(verified.draft().correlated(review.chain_id())).await;
        }

        let healthy = source.is::<MaintenanceChecked>()
            || source.is::<WorkflowActivated>()
            || (source.is::<VerificationInconclusive>() && evidence::recovered(&incident, &observed, case));

        if healthy {
            let completed = RunHealthy { incident, run_id };
            return self.advance(completed.draft().correlated(review.chain_id())).await;
        }

        Ok(())
    }

    async fn find_latest(&self, workflow_id: Uuid) -> Result<Option<On<dyn RecoveryEvent>>> {
        match queries::find_recovery(&self.db, workflow_id).await? {
            Some(event_id) => self.events.get_as(event_id).await,
            None => Ok(None),
        }
    }
}
