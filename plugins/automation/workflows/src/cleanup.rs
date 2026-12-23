use tanuki::prelude::*;
use tanuki::services::{Bots, Subscriptions};

use crate::models::OwnedSubscription;
use crate::queries;

const ACTOR: &str = "workflows";

#[derive(Service)]
pub struct WorkflowCleanup {
    db: Db,
    bots: Dep<dyn Bots>,
    subscriptions: Dep<dyn Subscriptions>,
}

impl WorkflowCleanup {
    pub async fn forget_workflow(&self, deleted: &BotSubscriptionDeleted) -> Result {
        let workflow_id = deleted.subscription_id;

        queries::delete_state(&self.db, workflow_id).await?;
        self.remove_steps(workflow_id, &deleted.deleted_by, deleted.deleted_by_user_id).await?;
        queries::delete_definition(&self.db, workflow_id).await
    }

    pub async fn forget_bot(&self, bot_id: Uuid) -> Result {
        for dependent in queries::list_dependent_subscriptions(&self.db, bot_id).await? {
            self.unsubscribe(dependent, ACTOR, None).await?;
        }
        for workflow_id in queries::list_definition_ids(&self.db, bot_id).await? {
            self.remove_steps(workflow_id, ACTOR, None).await?;
        }

        queries::delete_bot_state(&self.db, bot_id).await?;
        queries::delete_bot_revisions(&self.db, bot_id).await?;
        queries::delete_bot_definitions(&self.db, bot_id).await
    }

    async fn remove_steps(&self, workflow_id: Uuid, actor: &str, user_id: Option<Uuid>) -> Result {
        for step in queries::list_step_subscriptions(&self.db, workflow_id).await? {
            self.unsubscribe(step, actor, user_id).await?;
        }

        Ok(())
    }

    async fn unsubscribe(&self, owned: OwnedSubscription, actor: &str, user_id: Option<Uuid>) -> Result {
        match self.bots.find(owned.bot_id).await? {
            Some(bot) => self.subscriptions.unsubscribe(&bot, owned.id, actor, user_id).await,
            None => Ok(()),
        }
    }
}
