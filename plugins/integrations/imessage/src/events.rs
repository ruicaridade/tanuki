use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use regex::Regex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tanuki_plugin::protocol::{PluginConversation, PluginEvent, PluginOccurrence};
use tanuki_plugin::{Refusal, Result};
use uuid::Uuid;

use crate::NAME;

const LONGEST_ACTOR: usize = 100;

pub trait Event: Serialize + DeserializeOwned {
    const NAME: &'static str;

    fn draft(&self) -> PluginEvent {
        let data = serde_json::to_value(self).map(object).unwrap_or_default();
        PluginEvent { event_type: Self::NAME.to_owned(), data, ..PluginEvent::default() }
    }

    fn keyed(&self, key: String) -> PluginEvent {
        PluginEvent { key: Some(key), ..self.draft() }
    }

    fn of(event: &PluginOccurrence) -> Option<Self> {
        (event.event_type == Self::NAME).then(|| read(event).ok()).flatten()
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

events! {
    ImessageReceived => "imessage.message.received",
    ImessageStrangerWrote => "imessage.stranger.wrote",
    ImessageLinkRequested => "imessage.link.requested",
    ImessageAccountLinked => "imessage.account.linked",
    ImessageAccountUnlinked => "imessage.account.unlinked",
    ImessageRequested => "imessage.message.requested",
    ImessagePosted => "imessage.message.posted",
    ImessageTypingExpired => "imessage.typing.expired",
    ImessageWebhookRequested => "imessage.webhook.requested",
    ImessageBotConnected => "imessage.bot.connected",
    ImessageBotRefused => "imessage.bot.refused",
}

pub fn read<T: DeserializeOwned>(event: &PluginOccurrence) -> Result<T> {
    let data = Value::Object(event.data.clone());
    let unreadable = |error| Refusal::refused(format!("{} can't be read: {error}", event.event_type));
    serde_json::from_value(data).map_err(unreadable)
}

pub fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(fields) => fields,
        _ => Map::new(),
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Place {
    pub bot_id: Uuid,
    pub space_id: String,
    pub line_id: String,
}

impl Place {
    pub fn read(bot_id: Uuid, target: &str) -> Option<Self> {
        static TARGET: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(pho_spc_[0-9a-z]{1,56})/(pho_usr_[0-9a-z]{1,56})$").expect("a valid pattern")
        });

        let (_, [space_id, line_id]) = TARGET.captures(target)?.extract();
        Some(Self { bot_id, space_id: space_id.to_owned(), line_id: line_id.to_owned() })
    }

    pub fn target(&self) -> String {
        format!("{}/{}", self.space_id, self.line_id)
    }
}

#[derive(Serialize, Deserialize)]
pub struct ImessageReceived {
    pub bot_id: Uuid,
    pub space_id: String,
    pub line_id: String,
    pub message_id: String,
    pub sent_at: DateTime<Utc>,
    pub handle: String,
    pub text: String,
    pub attachments: Vec<String>,
}

impl ImessageReceived {
    pub fn place(&self) -> Place {
        Place { bot_id: self.bot_id, space_id: self.space_id.clone(), line_id: self.line_id.clone() }
    }

    pub fn conversation(&self) -> PluginConversation {
        let day = self.sent_at.date_naive();

        PluginConversation {
            key: format!("{NAME}:{}:{}:{day}", self.bot_id, self.space_id),
            actor_id: format!("{NAME}-{}", self.handle),
            memory_actor_id: self.memory_actor(),
            author_bot_id: None,
            starts_turn: true,
            target: Some(self.place().target()),
        }
    }

    fn memory_actor(&self) -> String {
        let actor = format!("private-{NAME}-{}-{}", self.bot_id, self.space_id);

        if actor.chars().count() <= LONGEST_ACTOR {
            return actor;
        }

        format!("private-{}", hex::encode(Sha256::digest(actor)))
    }
}

#[derive(Serialize, Deserialize)]
pub struct ImessageStrangerWrote {
    #[serde(flatten)]
    pub place: Place,
}

#[derive(Serialize, Deserialize)]
pub struct ImessageLinkRequested {
    #[serde(flatten)]
    pub place: Place,
    pub handle: String,
    pub digest: String,
}

#[derive(Serialize, Deserialize)]
pub struct ImessageAccountLinked {
    pub user_id: Uuid,
    pub handle: String,
}

#[derive(Serialize, Deserialize)]
pub struct ImessageAccountUnlinked {
    pub user_id: Uuid,
    pub handle: String,
}

#[derive(Serialize, Deserialize)]
pub struct ImessageRequested {
    #[serde(flatten)]
    pub place: Place,
    pub text: String,
}

#[derive(Serialize, Deserialize)]
pub struct ImessagePosted {
    #[serde(flatten)]
    pub place: Place,
    pub message_id: String,
}

#[derive(Serialize, Deserialize)]
pub struct ImessageTypingExpired {
    #[serde(flatten)]
    pub place: Place,
    pub request_id: Uuid,
    pub refreshes: u32,
}

#[derive(Serialize, Deserialize)]
pub struct ImessageWebhookRequested {
    pub bot_id: Uuid,
}

#[derive(Serialize, Deserialize)]
pub struct ImessageBotConnected {
    pub bot_id: Uuid,
}

#[derive(Serialize, Deserialize)]
pub struct ImessageBotRefused {
    pub bot_id: Uuid,
    pub reason: String,
}

#[derive(Deserialize)]
pub struct BotAssigned {
    pub bot_id: Uuid,
    pub previous_connection_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub struct ConnectionChanged {
    pub connection_id: Uuid,
}

#[derive(Deserialize)]
pub struct BotGone {
    pub bot_id: Uuid,
}

#[derive(Deserialize)]
pub struct TurnRequested {
    pub origin_event_id: Uuid,
}

#[derive(Deserialize)]
pub struct AccessRefused {
    pub bot_id: Uuid,
    #[serde(default)]
    pub initiator_user_id: Option<Uuid>,
    #[serde(default)]
    pub owner_emails: Vec<String>,
}

#[derive(Deserialize)]
pub struct MessageRequested {
    pub bot_id: Uuid,
    pub text: String,
}

#[derive(Deserialize)]
pub struct Said {
    pub text: String,
}
