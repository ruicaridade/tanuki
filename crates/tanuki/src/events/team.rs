use uuid::Uuid;

use crate::event::event;
use crate::events::BotEvent;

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
