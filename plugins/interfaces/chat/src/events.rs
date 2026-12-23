use tanuki::prelude::*;

use crate::schema::ThreadStatus;

#[event("chat.thread.created", is(PersonalEvent, BotEvent))]
pub struct ThreadCreated {
    pub user_id: Uuid,
    pub bot_id: Uuid,
    pub thread_id: Uuid,
}

#[event("chat.thread.updated", is(PersonalEvent, BotEvent))]
pub struct ThreadUpdated {
    pub user_id: Uuid,
    pub bot_id: Uuid,
    pub thread_id: Uuid,
}

#[event("chat.thread_status.changed", is(PersonalEvent, BotEvent), trigger_fields(status, archived))]
pub struct ThreadStatusChanged {
    pub user_id: Uuid,
    pub bot_id: Uuid,
    pub thread_id: Uuid,
    pub status: ThreadStatus,
    pub archived: bool,
}
