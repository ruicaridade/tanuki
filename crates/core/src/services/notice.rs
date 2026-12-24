use async_trait::async_trait;
use tanuki::Result;
use tanuki::clock::utc_now;
use tanuki::context::Context;
use tanuki::event::{Event, EventSink, Occurrence};
use tanuki::events::{BotNoticeRequested, BotTurnRequested, TurnDelivery, TurnEvent};
use tanuki::models::Subscription;
use tanuki::schema::conversation::Conversation;
use tanuki::schema::subscription::SubscriptionOrigin;
use tanuki::scope::{Dep, Service};
use tanuki::services::Notices;
use uuid::Uuid;

use crate::queries::{subscription as subscriptions, task as tasks};

const INSTRUCTION_LENGTH: usize = 80;
const ELLIPSIS: char = '…';

struct Audience {
    conversation: Conversation,
    occasion: String,
    automation: Option<Subscription>,
}

#[derive(Service)]
#[service(dyn Notices)]
pub struct NoticeService {
    events: EventSink,
    context: Dep<Context>,
}

impl NoticeService {
    pub async fn tell_subscriber(
        &self,
        subscription_id: Uuid,
        event: &Occurrence,
        text: &str,
        topic: &str,
    ) -> Result {
        let Some(subscription) = subscriptions::find_subscription(self.events.db(), subscription_id).await?
        else {
            return Ok(());
        };

        let answered = match subscription.delivery {
            TurnDelivery::Origin => self.at_origin(subscription.bot_id, event)?,
            TurnDelivery::None => None,
        };
        self.tell(answered.or_else(|| Audience::home(subscription)), text, topic).await
    }

    pub async fn remember_home(&self, subscription_id: Uuid, created: &Occurrence) -> Result {
        let subscription = subscriptions::find_subscription(self.events.db(), subscription_id).await?;

        if subscription.is_none_or(|subscription| subscription.origin == SubscriptionOrigin::System) {
            return Ok(());
        }

        if let Some(home) = self.find_home(created).await? {
            subscriptions::update_subscription_home(self.events.db(), subscription_id, &home).await?;
        }

        Ok(())
    }

    pub async fn is_errand(&self, about: &Occurrence) -> Result<bool> {
        let request = match about.envelope.causation_id {
            Some(cause) => self.events.get_as::<BotTurnRequested>(cause).await?,
            None => None,
        };
        let Some((bot_id, task_id)) =
            request.and_then(|request| Some((request.turn.bot_id, request.turn.task_id?)))
        else {
            return Ok(false);
        };

        let batch = tasks::find_task_batch(self.events.db(), task_id).await?;
        Ok(batch.is_some_and(|batch| batch.bot_id != bot_id))
    }

    async fn tell(&self, audience: Option<Audience>, text: &str, topic: &str) -> Result {
        let Some(audience) = audience else {
            return Ok(());
        };

        let notice = BotNoticeRequested {
            bot_id: audience.conversation.bot_id,
            text: audience.address(text),
            conversation: audience.conversation,
            repeats: 0,
        };
        let key = format!("{}:{topic}:{}", BotNoticeRequested::NAME, audience.occasion);
        self.events.emit(notice.keyed(key)).await?;
        Ok(())
    }

    async fn find_requester(&self, about: &Occurrence) -> Result<Option<Audience>> {
        let mut current = Some(about.clone());

        while let Some(event) = current {
            if let Some(turn) =
                event.on::<dyn TurnEvent>().filter(|event| event.turn().delivery == TurnDelivery::Origin)
            {
                let origin = self.events.get(turn.turn().origin_event_id).await?;
                return origin.map_or(Ok(None), |origin| self.at_origin(turn.turn().bot_id, &origin));
            }

            if let Some(subscription_id) =
                event.on::<BotTurnRequested>().and_then(|request| request.subscription_id)
            {
                match subscriptions::find_subscription(self.events.db(), subscription_id).await? {
                    None => return Ok(None),
                    Some(subscription) if subscription.origin != SubscriptionOrigin::System => {
                        return Ok(Audience::home(subscription));
                    }
                    Some(_) => {}
                }
            }

            current = match event.envelope.causation_id {
                Some(cause) => self.events.get(cause).await?,
                None => None,
            };
        }

        Ok(None)
    }

    fn at_origin(&self, bot_id: Uuid, origin: &Occurrence) -> Result<Option<Audience>> {
        let registry = &self.context.registry;
        let channel = registry
            .owner(origin.name())
            .and_then(|owner| registry.find(owner))
            .filter(|plugin| plugin.reply_channel().is_some_and(|channel| channel.answers(origin.kind())));

        let Some(plugin) = channel else {
            return Ok(None);
        };

        Ok(Some(Audience {
            conversation: Conversation {
                bot_id,
                plugin: plugin.name().to_owned(),
                event_type: origin.name().to_owned(),
                payload: origin.payload()?,
            },
            occasion: format!("{bot_id}:{}", origin.id()),
            automation: None,
        }))
    }
}

#[async_trait]
impl Notices for NoticeService {
    async fn find_home(&self, created: &Occurrence) -> Result<Option<Conversation>> {
        Ok(self.find_requester(created).await?.map(|requester| requester.conversation))
    }

    async fn tell_requester(&self, about: &Occurrence, text: &str, topic: &str) -> Result {
        let requester = self.find_requester(about).await?;
        self.tell(requester, text, topic).await
    }

    async fn tell_home(&self, subscription_id: Uuid, about: &Occurrence, text: &str, topic: &str) -> Result {
        let audience = match subscriptions::find_subscription(self.events.db(), subscription_id).await? {
            Some(subscription) => Audience::home(subscription),
            None => self.find_requester(about).await?,
        };
        self.tell(audience, text, topic).await
    }
}

impl Audience {
    fn home(subscription: Subscription) -> Option<Self> {
        let conversation = subscription.home.clone()?.0;
        let occasion = format!("{}:{}", subscription.id, utc_now().date_naive());
        Some(Self { conversation, occasion, automation: Some(subscription) })
    }

    fn address(&self, text: &str) -> String {
        let Some(automation) = &self.automation else {
            return text.to_owned();
        };

        match shorten(automation.instruction.as_deref().unwrap_or_default()) {
            instruction if instruction.is_empty() => {
                format!("About the automation you set up here: {text}")
            }
            instruction => format!("About the automation you set up here (\"{instruction}\"): {text}"),
        }
    }
}

fn shorten(text: &str) -> String {
    let whole = text.split_whitespace().collect::<Vec<_>>().join(" ");

    if whole.chars().count() <= INSTRUCTION_LENGTH {
        return whole;
    }

    let cut: String = whole.chars().take(INSTRUCTION_LENGTH).collect();
    let kept = cut.rsplit_once(' ').map_or("", |(kept, _)| kept);
    format!("{kept}{ELLIPSIS}")
}
