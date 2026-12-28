use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tanuki_plugin::protocol::{PluginConversation, PluginEvent, PluginOccurrence};
use uuid::Uuid;

use crate::NAME;
use crate::errors::Result;
use crate::text::private_memory_actor;

pub const TURN_OUTCOMES: [&str; 3] = ["bot.turn.completed", "bot.turn.skipped", "bot.turn.failed"];

pub trait Event: Serialize {
    const NAME: &'static str;

    fn event(&self) -> Result<PluginEvent> {
        Ok(PluginEvent {
            event_type: Self::NAME.to_owned(),
            data: serde_json::from_value(serde_json::to_value(self)?)?,
            ..PluginEvent::default()
        })
    }

    fn keyed(&self, key: String) -> Result<PluginEvent> {
        Ok(PluginEvent { key: Some(key), ..self.event()? })
    }
}

macro_rules! events {
    ($($event:ty => $name:literal),+ $(,)?) => {
        $(
            impl Event for $event {
                const NAME: &'static str = $name;
            }
        )+
    };
}

events!(
    TelegramMessageReceived => "telegram.message.received",
    TelegramStrangerWrote => "telegram.stranger.wrote",
    TelegramLinkRequested => "telegram.link.requested",
    TelegramAccountLinked => "telegram.account.linked",
    TelegramAccountUnlinked => "telegram.account.unlinked",
    TelegramMessageRequested => "telegram.message.requested",
    TelegramMessagePosted => "telegram.message.posted",
    TelegramTypingExpired => "telegram.typing.expired",
    TelegramWebhookRequested => "telegram.webhook.requested",
    TelegramBotConnected => "telegram.bot.connected",
    TelegramBotRefused => "telegram.bot.refused",
);

pub fn key_of<T: Event>(operation_id: Uuid) -> String {
    format!("{}:{operation_id}", T::NAME)
}

pub fn read<T: DeserializeOwned>(event: &PluginOccurrence) -> Result<T> {
    Ok(serde_json::from_value(Value::Object(event.data.clone()))?)
}

#[derive(Clone, Serialize, Deserialize)]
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

#[derive(Serialize, Deserialize)]
pub struct QuotedMessage {
    pub author: String,
    pub text: String,
}

#[derive(Serialize, Deserialize)]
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
    pub fn find(event: &PluginOccurrence) -> Result<Option<Self>> {
        if event.event_type != Self::NAME {
            return Ok(None);
        }

        Ok(Some(read(event)?))
    }

    pub fn place(&self) -> Place {
        Place { bot_id: self.bot_id, chat_id: self.chat_id, topic_id: self.topic_id }
    }

    pub fn answered_message(&self) -> Option<i64> {
        (!self.direct).then_some(self.message_id)
    }

    pub fn conversation(&self) -> PluginConversation {
        let (bot_id, chat_id) = (self.bot_id.to_string(), self.chat_id.to_string());
        let topic = self.topic_id.map(|topic| format!(":{topic}")).unwrap_or_default();

        PluginConversation {
            key: format!("{NAME}:{bot_id}:{chat_id}{topic}:{}", self.sent_at.date_naive()),
            actor_id: format!("{NAME}-{}", self.sender_id),
            memory_actor_id: private_memory_actor(&[NAME, &bot_id, &chat_id]),
            author_bot_id: None,
            starts_turn: true,
            target: Some(self.place().target()),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct TelegramStrangerWrote {
    #[serde(flatten)]
    pub place: Place,
    pub reply_to: Option<i64>,
}

#[derive(Serialize, Deserialize)]
pub struct TelegramLinkRequested {
    #[serde(flatten)]
    pub place: Place,
    pub telegram_id: i64,
    pub name: String,
    pub digest: String,
}

#[derive(Serialize)]
pub struct TelegramAccountLinked {
    pub user_id: Uuid,
    pub telegram_id: i64,
    pub name: String,
}

#[derive(Serialize)]
pub struct TelegramAccountUnlinked {
    pub user_id: Uuid,
    pub telegram_id: i64,
}

#[derive(Serialize, Deserialize)]
pub struct TelegramMessageRequested {
    #[serde(flatten)]
    pub place: Place,
    pub text: String,
}

#[derive(Serialize)]
pub struct TelegramMessagePosted {
    #[serde(flatten)]
    pub place: Place,
    pub message_id: i64,
}

#[derive(Serialize, Deserialize)]
pub struct TelegramTypingExpired {
    #[serde(flatten)]
    pub place: Place,
    pub message_id: i64,
    pub request_id: Uuid,
    pub refreshes: u32,
}

#[derive(Serialize)]
pub struct TelegramWebhookRequested {
    pub bot_id: Uuid,
}

#[derive(Serialize)]
pub struct TelegramBotConnected {
    pub bot_id: Uuid,
    pub username: String,
}

#[derive(Serialize)]
pub struct TelegramBotRefused {
    pub bot_id: Uuid,
    pub reason: String,
}

#[derive(Deserialize)]
pub struct AboutBot {
    pub bot_id: Uuid,
}

#[derive(Deserialize)]
pub struct AboutConnection {
    pub connection_id: Uuid,
}

#[derive(Deserialize)]
pub struct TurnRequested {
    pub origin_event_id: Uuid,
}

#[derive(Deserialize)]
pub struct TurnSkipped {
    pub bot_id: Uuid,
    #[serde(default)]
    pub initiator_user_id: Option<Uuid>,
    #[serde(default)]
    pub owner_emails: Vec<String>,
}

#[derive(Deserialize)]
pub struct Spoken {
    pub bot_id: Uuid,
    pub text: String,
}
