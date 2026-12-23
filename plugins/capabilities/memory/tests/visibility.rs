use sqlx::query_as;
use tanuki::memory::{PUBLIC_MEMORY_ACTOR, private_memory_actor};
use tanuki::prelude::*;
use tanuki::schema::access::TurnInitiator;
use tanuki::schema::turn::TurnInput;
use tanuki_memory::Memory;
use tanuki_testing::rehearsal::{Rehearsal, echo};
use tanuki_testing::{emit, scope};

#[event("rooms.message.received", is(Conversational))]
struct MessageReceived {
    room: String,
    private: bool,
}

impl Conversational for MessageReceived {
    fn conversation_key(&self) -> String {
        format!("rooms:{}:thread", self.room)
    }

    fn actor_id(&self) -> String {
        "ada".to_owned()
    }

    fn memory_actor_id(&self) -> String {
        if self.private { room_actor(&self.room) } else { PUBLIC_MEMORY_ACTOR.to_owned() }
    }
}

#[event("rooms.room.closed", is(VisibilityNarrowed))]
struct RoomClosed {
    room: String,
}

impl VisibilityNarrowed for RoomClosed {
    fn conversation_prefix(&self) -> String {
        format!("rooms:{}:", self.room)
    }

    fn memory_actor_id(&self) -> String {
        room_actor(&self.room)
    }
}

#[plugin("rooms", roles(TurnSource))]
#[derive(Clone, Default)]
struct Rooms;

impl Plugin for Rooms {}

#[async_trait]
impl TurnSource for Rooms {
    async fn compose_turn(&self, _: &Scope, _: &Occurrence, _: &Bot) -> Result<Option<TurnInput>> {
        Ok(Some(TurnInput::new("", "Hello")))
    }

    async fn initiator(&self, _: &Scope, _: &Occurrence) -> Result<Option<TurnInitiator>> {
        Ok(None)
    }
}

fn room_actor(room: &str) -> String {
    private_memory_actor(&["rooms", room])
}

async fn say(rehearsal: &Rehearsal, bot: &Bot, room: &str, private: bool) {
    let message = MessageReceived { room: room.to_owned(), private };
    let (conversation_key, memory_actor_id) = (message.conversation_key(), message.memory_actor_id());
    let requested = BotTurnRequested {
        turn: Turn {
            bot_id: bot.id,
            origin_event_id: emit(&rehearsal.running, message).await,
            origin_plugin: Some("rooms".to_owned()),
            conversation_key,
            delivery: TurnDelivery::None,
            initiator_user_id: None,
        },
        background: false,
        isolated: false,
        subscription_id: None,
        actor_id: "ada".to_owned(),
        memory_actor_id,
        instruction: None,
    };

    emit(&rehearsal.running, requested).await;
    let events = rehearsal.settle().await;
    assert!(!events.iter().any(|event| event.is::<BotTurnFailed>() || event.is::<HookFailed>()));
}

#[tokio::test]
async fn a_conversation_that_turns_private_leaves_public_memory() {
    let rehearsal = Rehearsal::start(echo, |tanuki| tanuki.plugin(Rooms).plugin(Memory)).await;
    let bot = rehearsal.add_bot("scout").await;

    say(&rehearsal, &bot, "lobby", false).await;
    say(&rehearsal, &bot, "hall", false).await;
    emit(&rehearsal.running, RoomClosed { room: "lobby".to_owned() }).await;
    rehearsal.settle().await;
    say(&rehearsal, &bot, "lobby", true).await;

    let find = "SELECT conversation_key, memory_actor_id, position FROM memory_messages ORDER BY 1, 3";
    let found: Vec<(String, String, i32)> =
        query_as(find).fetch_all(scope(&rehearsal.running).db()).await.unwrap();
    let hall = (0..2).map(|position| ("hall", PUBLIC_MEMORY_ACTOR.to_owned(), position));
    let lobby = (0..4).map(|position| ("lobby", room_actor("lobby"), position));
    let expected: Vec<_> = hall
        .chain(lobby)
        .map(|(room, actor, position)| (format!("rooms:{room}:thread"), actor, position))
        .collect();
    assert_eq!(found, expected);

    rehearsal.stop().await;
}
