use serde::{Deserialize, Serialize};
use tanuki_plugin::protocol::PluginOccurrence;
use uuid::Uuid;

use crate::desk::Desk;
use crate::errors::{Result, SlackError};
use crate::events::{Event, SlackMessageReceived};

const OUTCOMES: [&str; 3] = ["bot.turn.completed", "bot.turn.skipped", "bot.turn.failed"];

#[derive(Deserialize)]
pub struct Turn {
    pub bot_id: Uuid,
    pub origin_event_id: Uuid,
    #[serde(default)]
    pub initiator_user_id: Option<Uuid>,
    #[serde(default)]
    pub owner_emails: Vec<String>,
}

#[derive(Deserialize)]
pub struct MessageRequested {
    pub bot_id: Uuid,
    pub text: String,
    #[serde(default)]
    pub files: Vec<MessageFile>,
    #[serde(default)]
    pub speaker_user_id: Option<Uuid>,
    #[serde(default)]
    pub ends_turn: bool,
}

#[derive(Serialize, Deserialize)]
pub struct MessageFile {
    pub id: Uuid,
    pub name: String,
    pub size: u64,
}

#[derive(Deserialize)]
pub struct NoticeRequested {
    pub bot_id: Uuid,
    pub text: String,
}

#[derive(Deserialize)]
pub struct HookFailed {
    pub event_id: Uuid,
    #[serde(default)]
    pub operation_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub struct BotChanged {
    pub bot_id: Uuid,
}

impl Desk {
    pub async fn find_origin(&self, event_id: Uuid) -> Result<Option<SlackMessageReceived>> {
        let found = self.core.get_event(event_id).await?;
        Ok(found.as_ref().and_then(SlackMessageReceived::read))
    }

    pub async fn has_ended(&self, request_id: Uuid) -> Result<bool> {
        Ok(!self.core.caused(request_id, &OUTCOMES).await?.is_empty())
    }
}

pub fn origin_of(event: &PluginOccurrence) -> Result<SlackMessageReceived> {
    Ok(SlackMessageReceived::read(event).ok_or(SlackError::ReplyOrigin { event_id: event.id })?)
}
