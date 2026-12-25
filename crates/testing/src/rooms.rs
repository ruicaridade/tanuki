use tanuki::memory::{PUBLIC_MEMORY_ACTOR, private_memory_actor};
use tanuki::prelude::*;

use crate::rehearsal::SCRIPTED;

const ROOMS: &str = "rooms";

#[event("rooms.message.received", is(Conversational))]
pub struct RoomMessageReceived {
    pub room: String,
    pub private: bool,
}

impl RoomMessageReceived {
    pub fn request(&self, bot_id: Uuid, origin_event_id: Uuid) -> BotTurnRequested {
        BotTurnRequested {
            turn: Turn {
                bot_id,
                origin_event_id,
                origin_plugin: Some(SCRIPTED.to_owned()),
                conversation_key: self.conversation_key(),
                delivery: TurnDelivery::None,
                initiator_user_id: None,
                task_id: None,
                team_id: None,
            },
            background: false,
            isolated: false,
            subscription_id: None,
            actor_id: self.actor_id(),
            memory_actor_id: self.memory_actor_id(),
            instruction: None,
            finished_batch_id: None,
            team_message_id: None,
        }
    }
}

impl Conversational for RoomMessageReceived {
    fn conversation_key(&self) -> String {
        format!("{ROOMS}:{}:thread", self.room)
    }

    fn actor_id(&self) -> String {
        "ada".to_owned()
    }

    fn memory_actor_id(&self) -> String {
        if self.private { room_actor(&self.room) } else { PUBLIC_MEMORY_ACTOR.to_owned() }
    }
}

#[event("rooms.room.closed", is(VisibilityNarrowed))]
pub struct RoomClosed {
    pub room: String,
}

impl VisibilityNarrowed for RoomClosed {
    fn conversation_prefix(&self) -> String {
        format!("{ROOMS}:{}:", self.room)
    }

    fn memory_actor_id(&self) -> String {
        room_actor(&self.room)
    }
}

pub fn room_actor(room: &str) -> String {
    private_memory_actor(&[ROOMS, room])
}
