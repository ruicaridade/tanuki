use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::schema::subscription::{
    SubscriptionCreate, SubscriptionDelete, SubscriptionDetail, SubscriptionOrigin, SubscriptionTypeListItem,
};
use tanuki::services::{Author, Subscriptions};

#[derive(Service)]
pub struct SubscriptionTool {
    subscriptions: Dep<dyn Subscriptions>,
    context: Dep<Context>,
}

#[tools(external_write = false)]
impl SubscriptionTool {
    #[tool("List the kinds of events you can subscribe to, with the fields a filter can use.")]
    async fn list_event_types(&self) -> Result<Vec<SubscriptionTypeListItem>> {
        Ok(self.context.registry.subscribable_types())
    }

    #[tool("List the events that start a turn for you and who created each subscription.")]
    async fn list_subscriptions(&self, context: &ToolContext) -> Result<Vec<SubscriptionDetail>> {
        let found = self.subscriptions.list(&context.bot).await?;
        Ok(found.iter().map(Subscription::detail).collect())
    }

    #[tool(
        "Subscribe to events, so each matching event starts a turn for you. Filter on the event's fields, \
        for example channel_id equals the channel you were asked about, and put what to do in instruction. \
        Set delivery to none when you won't answer where the event happened; a message then needs a channel.",
        level = Edit
    )]
    async fn subscribe(
        &self,
        context: &ToolContext,
        draft: SubscriptionCreate,
    ) -> Result<SubscriptionDetail> {
        let author = Author {
            name: context.actor_id.clone(),
            user_id: context.initiator_user_id,
            origin: SubscriptionOrigin::Bot,
        };
        Ok(self.subscriptions.subscribe(&context.bot, draft, &author).await?.detail())
    }

    #[tool(
        "Remove a user-created or bot-created subscription. System rules are read-only.",
        level = Edit
    )]
    async fn unsubscribe(
        &self,
        context: &ToolContext,
        target: SubscriptionDelete,
    ) -> Result<Vec<SubscriptionDetail>> {
        let (subscription_id, user_id) = (target.subscription_id, context.initiator_user_id);
        self.subscriptions.unsubscribe(&context.bot, subscription_id, &context.actor_id, user_id).await?;
        self.list_subscriptions(context).await
    }
}
