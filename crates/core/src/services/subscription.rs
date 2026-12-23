use std::collections::HashSet;

use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::schema::subscription::{SubscriptionCreate, SubscriptionOrigin};
use tanuki::services::{Author, Subscriptions};

use crate::queries::subscription as queries;
use crate::services::{open_scope, quoted};

const PER_BOT: i64 = 200;

#[derive(Debug, thiserror::Error, Failure)]
pub enum SubscriptionError {
    #[error("no subscription {id} belongs to you")]
    #[failure(status = NOT_FOUND, name = "SubscriptionNotFoundError")]
    NotFound { id: Uuid },
    #[error("you can't subscribe to '{event_type}'; use one of {}", quoted(known))]
    #[failure(status = BAD_REQUEST, name = "SubscriptionTypeError")]
    Type { event_type: String, known: Vec<String> },
    #[error("the subscription was refused: {reason}")]
    #[failure(status = FORBIDDEN, name = "SubscriptionRefusedError")]
    Refused { reason: String },
    #[error("a bot can have at most {PER_BOT} subscriptions; remove one first")]
    #[failure(status = CONFLICT, name = "SubscriptionLimitError")]
    TooMany,
}

impl SubscriptionError {
    fn refused(reason: impl Into<String>) -> Self {
        Self::Refused { reason: reason.into() }
    }
}

#[derive(Service)]
#[service(dyn Subscriptions)]
pub struct SubscriptionService {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
}

#[async_trait]
impl Subscriptions for SubscriptionService {
    async fn create_managed(
        &self,
        bot: &Bot,
        draft: SubscriptionCreate,
        author: &Author,
    ) -> Result<Subscription> {
        if author.origin != SubscriptionOrigin::System
            && queries::count_bot_subscriptions(&self.db, bot.id).await? >= PER_BOT
        {
            return Err(SubscriptionError::TooMany.into());
        }

        let created = queries::create_subscription(&self.db, bot.id, &draft, author).await?;
        let event = BotSubscriptionCreated {
            bot_id: bot.id,
            subscription_id: created.id,
            event_type: created.event_type.clone(),
            created_by: author.name.clone(),
            created_by_user_id: author.user_id,
        };
        self.events.emit(event).await?;
        Ok(created)
    }

    async fn subscribe(&self, bot: &Bot, draft: SubscriptionCreate, author: &Author) -> Result<Subscription> {
        self.validate(bot, &draft).await?;
        self.create_managed(bot, draft, author).await
    }

    async fn ensure(&self, bot: &Bot, draft: SubscriptionCreate, author: &Author) -> Result {
        let (event_type, filter) = (&draft.event_type, &draft.filter);

        if !queries::exists_matching_subscription(&self.db, bot.id, event_type, filter).await? {
            self.create_managed(bot, draft, author).await?;
        }

        Ok(())
    }

    async fn list(&self, bot: &Bot) -> Result<Vec<Subscription>> {
        let types = self.context.registry.subscribable_types();
        let available: HashSet<_> = types.iter().map(|item| item.event_type.as_str()).collect();
        let mut found = queries::list_bot_subscriptions(&self.db, bot.id).await?;
        found.retain(|subscription| available.contains(subscription.event_type.as_str()));
        Ok(found)
    }

    async fn unsubscribe(
        &self,
        bot: &Bot,
        subscription_id: Uuid,
        deleted_by: &str,
        deleted_by_user_id: Option<Uuid>,
    ) -> Result {
        let subscription = queries::find_subscription(&self.db, subscription_id)
            .await?
            .filter(|subscription| subscription.bot_id == bot.id)
            .ok_or(SubscriptionError::NotFound { id: subscription_id })?;

        if subscription.origin == SubscriptionOrigin::System {
            return Err(SubscriptionError::refused("System rules are read-only.").into());
        }

        queries::delete_subscription(&self.db, subscription_id).await?;
        let event = BotSubscriptionDeleted {
            bot_id: bot.id,
            subscription_id,
            event_type: subscription.event_type,
            deleted_by: deleted_by.to_owned(),
            deleted_by_user_id,
        };
        self.events.emit(event).await?;
        Ok(())
    }

    async fn connected_plugins(&self, bot: &Bot) -> Result<HashSet<String>> {
        let used = queries::list_bot_event_types(&self.db, bot.id).await?;
        let offered = self.context.registry.subscribable_types().into_iter();
        Ok(offered.filter(|item| used.contains(&item.event_type)).map(|item| item.plugin).collect())
    }
}

impl SubscriptionService {
    async fn validate(&self, bot: &Bot, draft: &SubscriptionCreate) -> Result {
        let registry = &self.context.registry;
        let types = registry.subscribable_types();
        let event_type = draft.event_type.as_str();
        let unknown_type = || SubscriptionError::Type {
            event_type: event_type.to_owned(),
            known: types.iter().map(|item| item.event_type.clone()).collect(),
        };
        let offered = types.iter().find(|item| item.event_type == event_type).ok_or_else(unknown_type)?;

        let fields = draft.filter.conditions.iter().map(|condition| condition.field.as_str());
        let unknown: Vec<_> =
            fields.filter(|field| !offered.fields.iter().any(|known| known == field)).collect();

        if !unknown.is_empty() {
            let reason =
                format!("unknown fields {}; use any of {}", quoted(&unknown), quoted(&offered.fields));
            return Err(SubscriptionError::refused(reason).into());
        }

        let replies = registry.find(&offered.plugin).is_some_and(|plugin| plugin.reply_channel().is_some());

        if !replies && draft.delivery == TurnDelivery::Origin {
            let reason = "this event has no reply destination, set delivery to none";
            return Err(SubscriptionError::refused(reason).into());
        }

        let scope = open_scope(&self.context, &self.events);
        let refusal = match registry.observer(event_type) {
            Some(observer) => observer.refuses(&scope, bot, draft).await?,
            None => Some("nothing can confirm that you can see these events".to_owned()),
        };

        match refusal {
            Some(reason) => Err(SubscriptionError::refused(reason).into()),
            None => Ok(()),
        }
    }
}
