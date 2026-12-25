use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tanuki::memory::private_memory_actor;
use tanuki::prelude::*;

use crate::NAME;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Place {
    pub bot_id: Uuid,
    pub chat_id: i64,
    pub topic_id: Option<i64>,
}

impl Place {
    pub fn read(bot_id: Uuid, target: &str) -> Option<Self> {
        let (chat_id, topic_id) = match target.split_once('/') {
            Some((chat_id, topic_id)) => (chat_id, Some(topic_id.parse().ok()?)),
            None => (target, None),
        };

        Some(Self { bot_id, chat_id: chat_id.parse().ok()?, topic_id })
    }

    pub fn target(&self) -> String {
        match self.topic_id {
            Some(topic_id) => format!("{}/{topic_id}", self.chat_id),
            None => self.chat_id.to_string(),
        }
    }
}

macro_rules! happens_in_a_place {
    ($($event:ty),+ $(,)?) => {
        $(
            impl BotEvent for $event {
                fn bot_id(&self) -> Uuid {
                    self.place.bot_id
                }
            }
        )+
    };
}

happens_in_a_place!(
    TelegramStrangerWrote,
    TelegramLinkRequested,
    TelegramMessageRequested,
    TelegramMessagePosted,
    TelegramTypingExpired,
);

#[schema]
pub struct QuotedMessage {
    pub author: String,
    pub text: String,
}

#[event("telegram.message.received", is(Conversational), store_unmatched = false)]
pub struct TelegramMessageReceived {
    pub bot_id: Uuid,
    pub chat_id: i64,
    pub chat_title: Option<String>,
    pub topic_id: Option<i64>,
    pub message_id: i64,
    pub sent_at: DateTime<Utc>,
    pub sender_id: i64,
    pub sender_name: String,
    pub direct: bool,
    pub addressed: bool,
    pub text: String,
    pub attachments: Vec<String>,
    pub quoted: Option<QuotedMessage>,
}

impl TelegramMessageReceived {
    pub fn place(&self) -> Place {
        Place { bot_id: self.bot_id, chat_id: self.chat_id, topic_id: self.topic_id }
    }

    pub fn answered_message(&self) -> Option<i64> {
        (!self.direct).then_some(self.message_id)
    }
}

impl Conversational for TelegramMessageReceived {
    fn conversation_key(&self) -> String {
        let topic = self.topic_id.map(|topic| format!(":{topic}")).unwrap_or_default();
        format!("{NAME}:{}:{}{topic}:{}", self.bot_id, self.chat_id, self.sent_at.date_naive())
    }

    fn actor_id(&self) -> String {
        format!("{NAME}-{}", self.sender_id)
    }

    fn memory_actor_id(&self) -> String {
        private_memory_actor(&[NAME, &self.bot_id.to_string(), &self.chat_id.to_string()])
    }
}

#[event("telegram.stranger.wrote", is(BotEvent))]
pub struct TelegramStrangerWrote {
    #[serde(flatten)]
    pub place: Place,
    pub reply_to: Option<i64>,
}

#[event("telegram.link.requested", is(BotEvent))]
pub struct TelegramLinkRequested {
    #[serde(flatten)]
    pub place: Place,
    pub telegram_id: i64,
    pub name: String,
    pub digest: String,
}

#[event("telegram.account.linked", is(PersonalEvent))]
pub struct TelegramAccountLinked {
    pub user_id: Uuid,
    pub telegram_id: i64,
    pub name: String,
}

#[event("telegram.account.unlinked", is(PersonalEvent))]
pub struct TelegramAccountUnlinked {
    pub user_id: Uuid,
    pub telegram_id: i64,
}

#[event("telegram.message.requested", is(BotEvent))]
pub struct TelegramMessageRequested {
    #[serde(flatten)]
    pub place: Place,
    pub text: String,
}

#[event("telegram.message.posted", is(BotEvent))]
pub struct TelegramMessagePosted {
    #[serde(flatten)]
    pub place: Place,
    pub message_id: i64,
}

#[event("telegram.typing.expired", is(BotEvent))]
pub struct TelegramTypingExpired {
    #[serde(flatten)]
    pub place: Place,
    pub message_id: i64,
    pub request_id: Uuid,
    pub refreshes: u32,
}

#[event("telegram.webhook.requested", is(BotEvent))]
pub struct TelegramWebhookRequested {
    pub bot_id: Uuid,
}

#[event("telegram.bot.connected", is(BotEvent), activity)]
pub struct TelegramBotConnected {
    pub bot_id: Uuid,
    pub username: String,
}

#[event("telegram.bot.refused", is(BotEvent), activity)]
pub struct TelegramBotRefused {
    pub bot_id: Uuid,
    pub reason: String,
}
