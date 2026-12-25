use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tanuki::memory::private_memory_actor;
use tanuki::prelude::*;

use crate::NAME;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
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
    ImessageStrangerWrote,
    ImessageLinkRequested,
    ImessageRequested,
    ImessagePosted,
    ImessageTypingExpired,
);

#[event("imessage.message.received", is(Conversational), store_unmatched = false)]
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
}

impl Conversational for ImessageReceived {
    fn conversation_key(&self) -> String {
        format!("{NAME}:{}:{}:{}", self.bot_id, self.space_id, self.sent_at.date_naive())
    }

    fn actor_id(&self) -> String {
        format!("{NAME}-{}", self.handle)
    }

    fn memory_actor_id(&self) -> String {
        private_memory_actor(&[NAME, &self.bot_id.to_string(), &self.space_id])
    }
}

#[event("imessage.stranger.wrote", is(BotEvent))]
pub struct ImessageStrangerWrote {
    #[serde(flatten)]
    pub place: Place,
}

#[event("imessage.link.requested", is(BotEvent))]
pub struct ImessageLinkRequested {
    #[serde(flatten)]
    pub place: Place,
    pub handle: String,
    pub digest: String,
}

#[event("imessage.account.linked", is(PersonalEvent))]
pub struct ImessageAccountLinked {
    pub user_id: Uuid,
    pub handle: String,
}

#[event("imessage.account.unlinked", is(PersonalEvent))]
pub struct ImessageAccountUnlinked {
    pub user_id: Uuid,
    pub handle: String,
}

#[event("imessage.message.requested", is(BotEvent))]
pub struct ImessageRequested {
    #[serde(flatten)]
    pub place: Place,
    pub text: String,
}

#[event("imessage.message.posted", is(BotEvent))]
pub struct ImessagePosted {
    #[serde(flatten)]
    pub place: Place,
    pub message_id: String,
}

#[event("imessage.typing.expired", is(BotEvent))]
pub struct ImessageTypingExpired {
    #[serde(flatten)]
    pub place: Place,
    pub request_id: Uuid,
    pub refreshes: u32,
}

#[event("imessage.webhook.requested", is(BotEvent))]
pub struct ImessageWebhookRequested {
    pub bot_id: Uuid,
}

#[event("imessage.bot.connected", is(BotEvent), activity)]
pub struct ImessageBotConnected {
    pub bot_id: Uuid,
}

#[event("imessage.bot.refused", is(BotEvent), activity)]
pub struct ImessageBotRefused {
    pub bot_id: Uuid,
    pub reason: String,
}
