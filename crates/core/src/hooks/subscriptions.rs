use tanuki::hooks::{Hook, HookSource};
use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::services::{Access, Bots, Identities};

use crate::engine::MATCHES;
use crate::engine::registry::SUBSCRIPTION_PREFIX;
use crate::queries::{event as events, subscription as queries};
use crate::services::subscription_matcher::{list_matching, partition};

pub struct SubscriptionHooks {
    plugins: Arc<PluginRegistry>,
}

impl SubscriptionHooks {
    pub fn new(plugins: Arc<PluginRegistry>) -> Self {
        Self { plugins }
    }

    fn hook(&self, subscription_id: Uuid, bot_id: Option<Uuid>) -> Hook {
        let mut builder = Hook::on::<dyn Conversational>("subscriptions", "request_turn").queue(MATCHES);

        if let Some(bot_id) = bot_id {
            builder = builder.partition(move |event| partition(bot_id, &event.conversation_key()));
        }

        let plugins = self.plugins.clone();
        let mut hook = builder.run(move |event, scope| {
            let plugins = plugins.clone();
            async move { request_turn(&plugins, subscription_id, event, &scope).await }
        });
        hook.subscription_id = Some(subscription_id);
        hook.renamed(&format!("{SUBSCRIPTION_PREFIX}{subscription_id}"))
    }
}

#[async_trait]
impl HookSource for SubscriptionHooks {
    async fn matching(&self, db: &Db, event: &Occurrence) -> Result<Vec<Hook>> {
        let Some(conversational) = event.on::<dyn Conversational>() else {
            return Ok(Vec::new());
        };

        if !conversational.starts_turn() || self.plugins.owner(event.name()).is_none() {
            return Ok(Vec::new());
        }

        let matched = list_matching(db, &conversational).await?;
        Ok(matched.iter().map(|found| self.hook(found.id, Some(found.bot_id))).collect())
    }

    fn resolve(&self, name: &str) -> Option<Hook> {
        let subscription_id = name.strip_prefix(SUBSCRIPTION_PREFIX)?.parse().ok()?;
        Some(self.hook(subscription_id, None))
    }
}

async fn request_turn(
    plugins: &PluginRegistry,
    subscription_id: Uuid,
    event: On<dyn Conversational>,
    scope: &Scope,
) -> Result {
    let occurrence = event.occurrence();
    let db = scope.db();
    let Some(subscription) = queries::find_subscription(db, subscription_id).await? else {
        return Ok(());
    };
    let Some(plugin) = plugins.owner(occurrence.name()) else {
        return Ok(());
    };
    let conversation_key = event.conversation_key();

    if subscription.filter.in_conversation {
        let (name, bot_id) = (BotTurnRequested::NAME, subscription.bot_id);

        if !events::exists_bot_turn(db, name, bot_id, &conversation_key).await? {
            return Ok(());
        }
    }

    let bot = scope.get::<dyn Bots>().await?.find(subscription.bot_id).await?;
    let (Some(bot), Some(source)) = (bot, plugins.turn_source(plugin)) else {
        return Ok(());
    };

    let initiator_user_id = find_initiator(source, occurrence, scope).await?;
    let turn = Turn {
        bot_id: bot.id,
        origin_event_id: event.id(),
        origin_plugin: Some(plugin.to_owned()),
        conversation_key,
        delivery: subscription.delivery,
        initiator_user_id,
        task_id: None,
        team_id: None,
    };
    let access = scope.get::<dyn Access>().await?;

    if !may_start(&*access, &bot, &subscription, initiator_user_id).await? {
        let reason = TurnSkipReason::AccessDenied;
        let key = format!("{}:{reason}:{}:{}", BotTurnSkipped::NAME, event.id(), bot.id);
        let skipped = BotTurnSkipped {
            turn,
            reason,
            subscription_id: Some(subscription.id),
            answered_by: None,
            owner_emails: access.owner_emails(&bot).await?,
        };
        scope.events().emit(skipped.keyed(key)).await?;
        return Ok(());
    }

    let requested = BotTurnRequested {
        turn,
        background: occurrence.kind().background,
        isolated: event.envelope().isolated,
        subscription_id: Some(subscription.id),
        actor_id: event.actor_id(),
        memory_actor_id: event.memory_actor_id(),
        instruction: subscription.instruction,
        finished_batch_id: None,
        team_message_id: None,
    };
    scope.events().emit(requested).await?;
    Ok(())
}

async fn find_initiator(source: &dyn TurnSource, event: &Occurrence, scope: &Scope) -> Result<Option<Uuid>> {
    let Some(found) = source.initiator(scope, event).await? else {
        return Ok(None);
    };
    let Some(identity) = found.identity else {
        return Ok(found.user_id);
    };

    let identities = scope.get::<dyn Identities>().await?;
    Ok(Some(identities.resolve(&identity).await?.id))
}

async fn may_start(
    access: &dyn Access,
    bot: &Bot,
    subscription: &Subscription,
    initiator_user_id: Option<Uuid>,
) -> Result<bool> {
    if access.allows(bot, initiator_user_id, BotAccessLevel::Use).await? {
        return Ok(true);
    }

    let creator = subscription.created_by_user_id;
    Ok(creator.is_some() && access.allows(bot, creator, BotAccessLevel::Edit).await?)
}
