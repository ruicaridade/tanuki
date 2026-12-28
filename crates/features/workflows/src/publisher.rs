use std::collections::HashMap;

use chrono::{DateTime, Utc};
use tanuki::clock::utc_now;
use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::queries::subscription as subscriptions;
use tanuki::schema::conversation::Conversation;
use tanuki::schema::subscription::{
    SubscriptionCondition, SubscriptionCreate, SubscriptionDetail, SubscriptionFilter, SubscriptionOrigin,
};
use tanuki::services::{Author, Notices, Subscriptions};

use crate::errors::WorkflowError;
use crate::events::{DraftDeleted, StepReady, WorkflowSaved};
use crate::library::WorkflowLibrary;
use crate::models::{WorkflowRevision, read_stored};
use crate::queries;
use crate::revisions::{RevisionCreate, UNTITLED, WorkflowRevisions};
use crate::safeguard::WorkflowSafeguard;
use crate::schema::{Automation, SubscriptionDraft, Upkeep, WorkflowCreate, WorkflowDetail, WorkflowGraph};
use crate::validation::{ValidWorkflow, WorkflowValidator};

#[derive(Service)]
pub struct WorkflowPublisher {
    db: Db,
    events: EventSink,
    subscriptions: Dep<dyn Subscriptions>,
    notices: Dep<dyn Notices>,
    library: Dep<WorkflowLibrary>,
    validator: Dep<WorkflowValidator>,
    revisions: Dep<WorkflowRevisions>,
    safeguard: Dep<WorkflowSafeguard>,
}

impl WorkflowPublisher {
    pub async fn publish(
        &self,
        bot: &Bot,
        user: &User,
        draft: &WorkflowCreate,
        upkeep: &Upkeep,
        origin: SubscriptionOrigin,
    ) -> Result<WorkflowDetail> {
        let valid = self.validator.check(bot, user, draft, origin).await?;
        let author = Author { origin, ..Author::user(user) };

        let replaced = self.take_draft(draft, &valid.agents).await?;
        let (subscription, reserved) = if draft.draft {
            let reserved = self.reserve(draft, &author, replaced).await?;
            (reserved.subscription.clone(), Some(reserved))
        } else {
            (self.activate(bot, user, draft, &author, replaced, &valid).await?.detail(), None)
        };

        queries::create_definition(&self.db, subscription.id, bot.id, &draft.layout, reserved.as_ref())
            .await?;

        let revision = RevisionCreate {
            workflow_id: subscription.id,
            bot_id: bot.id,
            user_id: user.id,
            plan: draft,
            upkeep,
            origin,
            cause: self.events.cause(),
        };
        let revision = self.revisions.record(revision).await?;

        let saved = WorkflowSaved {
            bot_id: bot.id,
            subscription_id: subscription.id,
            draft: draft.draft,
            user_id: user.id,
        };
        self.events.emit(saved).await?;

        Ok(WorkflowDetail {
            maintenance: self.safeguard.maintenance(revision.delegated),
            maintenance_goal: None,
            revision_id: Some(revision.id),
            verification_pending: false,
            simulation: valid.simulation,
            draft: draft.draft,
            bot_id: bot.id,
            subscription,
            layout: Some(draft.layout.clone()),
        })
    }

    pub async fn revise(
        &self,
        bot: &Bot,
        user: &User,
        workflow_id: Uuid,
        revision_id: Uuid,
        automation: Automation,
    ) -> Result<WorkflowDetail> {
        let previous = queries::find_latest_revision(&self.db, workflow_id).await?.filter(|previous| {
            previous.id == revision_id
                && previous.delegated
                && previous.user_id == user.id
                && previous.bot_id == bot.id
        });
        let previous = previous.ok_or_else(WorkflowError::invalid)?;

        let draft = automation.replacing(previous.workflow()?, workflow_id);
        let saved = self.publish(bot, user, &draft, &Upkeep::default(), SubscriptionOrigin::Bot).await?;

        if saved.subscription.id != workflow_id {
            queries::update_state_owner(&self.db, workflow_id, saved.subscription.id).await?;
        }

        Ok(saved)
    }

    pub async fn stage(
        &self,
        draft_id: Uuid,
        bot_id: Uuid,
        user: &User,
        subscription: SubscriptionCreate,
        created_at: DateTime<Utc>,
        cause: &Occurrence,
    ) -> Result<WorkflowRevision> {
        let author = Author { origin: SubscriptionOrigin::Bot, ..Author::user(user) };
        let home = self.notices.find_home(cause).await?;
        let staged = describe_draft(draft_id, &subscription, &author, created_at, home);
        let plan =
            WorkflowCreate { draft: true, ..WorkflowCreate::new(read_stored(UNTITLED)?, None, subscription) };

        queries::create_definition(&self.db, draft_id, bot_id, &plan.layout, Some(&staged)).await?;

        let revision = RevisionCreate {
            workflow_id: draft_id,
            bot_id,
            user_id: user.id,
            plan: &plan,
            upkeep: &Upkeep::default(),
            origin: SubscriptionOrigin::Bot,
            cause: Some(cause),
        };
        self.revisions.record(revision).await
    }

    pub async fn discard(&self, bot: &Bot, user: &User, draft_id: Uuid) -> Result {
        let definition = queries::find_locked_definition(&self.db, draft_id).await?;
        let editable = self.library.editable(user).await?;
        let discardable = definition.is_some_and(|definition| {
            definition.draft.is_some()
                && definition.bot_id == bot.id
                && controls(&editable, definition.graph())
        });

        if !discardable {
            return Err(WorkflowError::NotFound { id: draft_id }.into());
        }

        queries::delete_definition(&self.db, draft_id).await?;
        self.events.emit(DraftDeleted { bot_id: bot.id, draft_id, user_id: user.id }).await?;
        Ok(())
    }

    async fn take_draft(
        &self,
        draft: &WorkflowCreate,
        agents: &HashMap<Uuid, Bot>,
    ) -> Result<Option<SubscriptionDraft>> {
        let existing = match draft.replaces {
            Some(replaced) => queries::find_locked_definition(&self.db, replaced).await?,
            None => None,
        };
        let Some(existing) = existing.filter(|existing| existing.draft.is_some()) else {
            return Ok(None);
        };

        let same_shape = existing.graph.is_some() == draft.graph().is_some();
        if !same_shape || !agents.contains_key(&existing.bot_id) || !controls(agents, existing.graph()) {
            return Err(WorkflowError::invalid().into());
        }

        queries::delete_definition(&self.db, existing.subscription_id).await?;
        Ok(existing.draft.map(|draft| draft.0))
    }

    async fn reserve(
        &self,
        draft: &WorkflowCreate,
        author: &Author,
        replaced: Option<SubscriptionDraft>,
    ) -> Result<SubscriptionDraft> {
        if draft.replaces.is_some() && replaced.is_none() {
            return Err(WorkflowError::invalid().into());
        }

        let (origin, home) = match replaced {
            Some(replaced) => (replaced.subscription.origin, replaced.home),
            None => (author.origin, None),
        };
        let home = match (home, self.events.cause()) {
            (None, Some(cause)) => self.notices.find_home(cause).await?,
            (home, _) => home,
        };

        let id = draft.replaces.unwrap_or_else(Uuid::now_v7);
        let author = Author { origin, ..author.clone() };
        Ok(describe_draft(id, &draft.subscription, &author, utc_now(), home))
    }

    async fn activate(
        &self,
        bot: &Bot,
        user: &User,
        draft: &WorkflowCreate,
        author: &Author,
        replaced: Option<SubscriptionDraft>,
        valid: &ValidWorkflow,
    ) -> Result<Subscription> {
        let (origin, home) = match (replaced, draft.replaces) {
            (Some(replaced), _) => (replaced.subscription.origin, replaced.home),
            (None, None) => (author.origin, None),
            (None, Some(workflow_id)) => {
                let previous = self.find_replaced(workflow_id, bot, &valid.agents).await?;
                let definition = queries::find_definition(&self.db, workflow_id).await?;
                let graph = definition.as_ref().and_then(|definition| definition.graph());

                if graph.is_some() && (draft.graph().is_none() || !controls(&valid.agents, graph)) {
                    return Err(WorkflowError::invalid().into());
                }
                if is_unchanged(&previous, graph, bot, user, draft) {
                    queries::delete_definition(&self.db, workflow_id).await?;
                    return Ok(previous);
                }

                let owner = valid.agents.get(&previous.bot_id).unwrap_or(bot);
                self.subscriptions.unsubscribe(owner, workflow_id, &author.name, author.user_id).await?;
                (previous.origin, previous.home.map(|home| home.0))
            }
        };

        let author = Author { origin, ..author.clone() };
        let requested = draft.subscription.clone();
        let subscription = match valid.signal {
            Some(_) => self.subscriptions.create_managed(bot, requested, &author).await?,
            None => self.subscriptions.subscribe(bot, requested, &author).await?,
        };

        if let Some(home) = home {
            subscriptions::update_subscription_home(&self.db, subscription.id, &home).await?;
        }
        if let Some(graph) = draft.graph() {
            self.register_steps(graph, &subscription, &author, valid).await?;
        }

        Ok(subscription)
    }

    async fn find_replaced(
        &self,
        workflow_id: Uuid,
        bot: &Bot,
        agents: &HashMap<Uuid, Bot>,
    ) -> Result<Subscription> {
        let previous = queries::find_locked_subscription(&self.db, workflow_id).await?.filter(|previous| {
            previous.event_type != StepReady::NAME
                && (previous.bot_id == bot.id || agents.contains_key(&previous.bot_id))
        });
        let previous = previous.ok_or(WorkflowError::NotFound { id: workflow_id })?;

        if previous.origin == SubscriptionOrigin::System {
            return Err(WorkflowError::ReadOnly.into());
        }

        Ok(previous)
    }

    async fn register_steps(
        &self,
        graph: &WorkflowGraph,
        subscription: &Subscription,
        author: &Author,
        valid: &ValidWorkflow,
    ) -> Result {
        let primary = graph.roots().next().filter(|_| valid.signal.is_none());

        for agent in graph.agents().filter(|agent| primary.is_none_or(|primary| primary.id != agent.id)) {
            let Some(bot) = valid.agents.get(&agent.bot_id) else {
                return Err(WorkflowError::invalid().into());
            };

            let route = SubscriptionCondition::equals("route", format!("{}:{}", subscription.id, agent.id));
            let step = SubscriptionCreate {
                event_type: read_stored(StepReady::NAME)?,
                filter: SubscriptionFilter { conditions: vec![route], in_conversation: false },
                instruction: Some(agent.instruction.clone()),
                delivery: TurnDelivery::None,
                expires_at: subscription.expires_at,
            };
            self.subscriptions.ensure(bot, step, author).await?;
        }

        Ok(())
    }
}

fn describe_draft(
    id: Uuid,
    requested: &SubscriptionCreate,
    author: &Author,
    created_at: DateTime<Utc>,
    home: Option<Conversation>,
) -> SubscriptionDraft {
    let subscription = SubscriptionDetail {
        id,
        event_type: requested.event_type.to_string(),
        filter: requested.filter.clone(),
        instruction: requested.instruction.as_ref().map(ToString::to_string),
        delivery: requested.delivery,
        origin: author.origin,
        created_by: author.name.clone(),
        expires_at: requested.expires_at,
        created_at,
    };
    SubscriptionDraft { subscription, home }
}

fn controls(agents: &HashMap<Uuid, Bot>, graph: Option<&WorkflowGraph>) -> bool {
    graph.is_none_or(|graph| graph.bot_ids().all(|bot_id| agents.contains_key(&bot_id)))
}

fn is_unchanged(
    previous: &Subscription,
    graph: Option<&WorkflowGraph>,
    bot: &Bot,
    user: &User,
    draft: &WorkflowCreate,
) -> bool {
    let requested = &draft.subscription;
    let same_graph = match (graph, draft.graph()) {
        (Some(graph), Some(wanted)) => graph.same_plan(wanted),
        (None, None) => true,
        _ => false,
    };

    same_graph
        && previous.bot_id == bot.id
        && previous.created_by_user_id == Some(user.id)
        && previous.event_type == *requested.event_type
        && previous.filter.0 == requested.filter
        && previous.instruction.as_deref() == requested.instruction.as_deref()
        && previous.delivery == requested.delivery
        && previous.expires_at == requested.expires_at
}
