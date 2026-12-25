use uuid::Uuid;

use crate::event::event;
use crate::events::{BotEvent, PersonalEvent};

#[event("bot.team.created", is(BotEvent))]
pub struct TeamCreated {
    pub bot_id: Uuid,
    pub team_id: Uuid,
    pub name: String,
    pub member_ids: Vec<Uuid>,
    pub user_id: Option<Uuid>,
}

#[event("bot.team.updated", is(BotEvent))]
pub struct TeamUpdated {
    pub bot_id: Uuid,
    pub team_id: Uuid,
    pub name: String,
    pub member_ids: Vec<Uuid>,
    pub user_id: Option<Uuid>,
}

#[event("bot.team.deleted", is(BotEvent))]
pub struct TeamDeleted {
    pub bot_id: Uuid,
    pub team_id: Uuid,
    pub name: String,
    pub user_id: Option<Uuid>,
}

#[event("bot.team_message.received", is(BotEvent, PersonalEvent), starts_workflows = false)]
pub struct TeamMessageReceived {
    pub bot_id: Uuid,
    pub team_id: Uuid,
    pub conversation_key: String,
    pub recipient_id: Uuid,
    pub user_id: Uuid,
    pub message_id: Uuid,
    pub text: String,
    #[serde(default)]
    pub sent_as: Option<Uuid>,
}
