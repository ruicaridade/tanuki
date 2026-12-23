use uuid::Uuid;

use crate::event::event;
use crate::events::{BotEvent, PersonalEvent};

#[event("api.message.received", is(PersonalEvent, BotEvent))]
pub struct ApiMessageReceived {
    pub user_id: Uuid,
    pub bot_id: Uuid,
    pub session_id: String,
    pub text: String,
}

impl ApiMessageReceived {
    pub fn conversation_key(&self) -> String {
        format!("api:{}:{}", self.user_id.simple(), self.session_id)
    }
}

#[event("mcp.call.received", is(PersonalEvent, BotEvent))]
pub struct McpCallReceived {
    pub user_id: Uuid,
    pub bot_id: Uuid,
    pub tool: String,
}

#[event("mcp.call.completed", is(PersonalEvent, BotEvent))]
pub struct McpCallCompleted {
    pub user_id: Uuid,
    pub bot_id: Uuid,
    pub request_id: Uuid,
    pub failed: bool,
}
