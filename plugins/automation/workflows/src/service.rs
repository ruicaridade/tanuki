use tanuki::prelude::*;
use tanuki::schema::subscription::{SubscriptionCreate, SubscriptionOrigin};

use crate::errors::WorkflowError;
use crate::library::describe;
use crate::models::read_stored;
use crate::publisher::WorkflowPublisher;
use crate::queries;
use crate::revisions::{RevisionCreate, WorkflowRevisions};
use crate::safeguard::WorkflowSafeguard;
use crate::schema::{Maintenance, Upkeep, WorkflowCreate, WorkflowDetail, WorkflowPlan, WorkflowSave};
use crate::validation::WorkflowValidator;

#[derive(Service)]
pub struct WorkflowService {
    db: Db,
    events: EventSink,
    validator: Dep<WorkflowValidator>,
    publisher: Dep<WorkflowPublisher>,
    revisions: Dep<WorkflowRevisions>,
    safeguard: Dep<WorkflowSafeguard>,
}

impl WorkflowService {
    pub async fn save(&self, bot: &Bot, user: &User, draft: WorkflowSave) -> Result<WorkflowDetail> {
        let (plan, upkeep) = draft.split();

        if upkeep.maintenance == Maintenance::Automatic && !self.safeguard.is_available() {
            let reason = "Enable maintenance before turning on automatic maintenance.";
            return Err(WorkflowError::because(reason).into());
        }

        let saved = self.publisher.publish(bot, user, &plan, &upkeep, SubscriptionOrigin::User).await?;

        if saved.maintenance == Maintenance::Manual {
            return Ok(saved);
        }

        let saved = WorkflowDetail { maintenance_goal: Some(upkeep.goal().to_owned()), ..saved };
        if saved.draft { Ok(saved) } else { self.safeguard.request_review(saved).await }
    }

    pub async fn create_for_bot(&self, bot: &Bot, user: &User, plan: WorkflowPlan) -> Result<WorkflowDetail> {
        self.validator.check_plan(bot, user, &plan)?;

        let reviewed = plan.activate && self.safeguard.requires_review(&plan.graph)?;
        let draft = plan.workflow();
        let draft = WorkflowCreate { draft: draft.draft || reviewed, ..draft };
        let saved = self.publish(bot, user, &draft).await?;

        if reviewed { self.safeguard.request_review(saved).await } else { Ok(saved) }
    }

    pub async fn activate_for_bot(&self, bot: &Bot, user: &User, draft_id: Uuid) -> Result<WorkflowDetail> {
        let missing = WorkflowError::NotFound { id: draft_id };
        let definition = queries::find_locked_definition(&self.db, draft_id).await?;
        let definition = definition.filter(|definition| definition.bot_id == bot.id);
        let Some(definition) = &definition else {
            return Err(missing.into());
        };
        let (Some(graph), Some(saved)) = (definition.graph(), definition.draft.as_deref()) else {
            return Err(missing.into());
        };
        let subscription = &saved.subscription;

        if subscription.origin != SubscriptionOrigin::Bot || subscription.created_by != user.actor_id() {
            return Err(missing.into());
        }

        let reviewed = self.safeguard.requires_review(graph)?;

        if reviewed {
            self.safeguard.refuse_repeat(draft_id).await?;
        }
        if let Some(cause) = self.events.cause()
            && let Some(request) = cause.on::<BotTurnRequested>()
        {
            self.record_activation(bot, user, draft_id, &request).await?;
        }
        if reviewed {
            let detail = describe(bot.id, subscription.clone(), Some(definition))?;
            return self.safeguard.request_review(detail).await;
        }

        let layout = definition.layout()?;
        let instruction = match graph.roots().next() {
            Some(root) => Some(root.instruction.clone()),
            None => subscription.instruction.as_deref().map(read_stored).transpose()?,
        };
        let subscription = SubscriptionCreate {
            event_type: read_stored(&subscription.event_type)?,
            filter: subscription.filter.clone(),
            instruction,
            delivery: subscription.delivery,
            expires_at: subscription.expires_at,
        };
        let draft = WorkflowCreate {
            replaces: Some(draft_id),
            ..WorkflowCreate::new(layout.title, layout.graph, subscription)
        };

        self.publish(bot, user, &draft).await
    }

    async fn publish(&self, bot: &Bot, user: &User, draft: &WorkflowCreate) -> Result<WorkflowDetail> {
        self.publisher.publish(bot, user, draft, &Upkeep::default(), SubscriptionOrigin::Bot).await
    }

    async fn record_activation(
        &self,
        bot: &Bot,
        user: &User,
        draft_id: Uuid,
        request: &On<BotTurnRequested>,
    ) -> Result {
        let actor = self.revisions.actor(request).await?;
        let authored = queries::find_latest_revision(&self.db, draft_id)
            .await?
            .filter(|revision| revision.delegated && revision.visibility.as_ref() == Some(&actor));
        let Some(authored) = authored else {
            return Err(WorkflowError::because("Activate from the original authoring context.").into());
        };

        let plan = WorkflowCreate { replaces: Some(draft_id), ..authored.workflow()? };
        let revision = RevisionCreate {
            workflow_id: draft_id,
            bot_id: bot.id,
            user_id: user.id,
            plan: &plan,
            upkeep: &Upkeep::default(),
            origin: SubscriptionOrigin::Bot,
            cause: Some(request.occurrence()),
        };
        self.revisions.record(revision).await?;
        Ok(())
    }
}
