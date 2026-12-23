use std::sync::{Mutex, mpsc};
use std::time::Duration;

use sqlx::{query_as, query_scalar};
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::prelude::*;
use tanuki::turn::HarnessTurn;
use tanuki_memory::Memory;
use tanuki_testing::rehearsal::{Rehearsal, echo};
use tanuki_testing::rooms::{RoomClosed, room_actor};
use tanuki_testing::{emit, request_turn, scope};
use tokio::sync::Semaphore;
use tokio::task::block_in_place;
use tokio::time::{sleep, timeout};

const PATIENCE: Duration = Duration::from_secs(20);

async fn say(rehearsal: &Rehearsal, bot: &Bot, room: &str, private: bool) {
    request_turn(&rehearsal.running, bot, room, private).await;
    settle(rehearsal).await;
}

async fn settle(rehearsal: &Rehearsal) {
    let events = rehearsal.settle().await;
    assert!(!events.iter().any(|event| event.is::<BotTurnFailed>() || event.is::<HookFailed>()));
}

async fn close(rehearsal: &Rehearsal, room: &str) -> Uuid {
    emit(&rehearsal.running, RoomClosed { room: room.to_owned() }).await
}

async fn recorded(rehearsal: &Rehearsal) -> Vec<(String, String, i32)> {
    let find = "SELECT conversation_key, memory_actor_id, position FROM memory_messages ORDER BY 1, 3";
    query_as(find).fetch_all(scope(&rehearsal.running).db()).await.unwrap()
}

fn messages(room: &str, actor: &str, count: i32) -> Vec<(String, String, i32)> {
    (0..count).map(|position| (format!("rooms:{room}:thread"), actor.to_owned(), position)).collect()
}

#[tokio::test]
async fn a_conversation_that_turns_private_leaves_public_memory() {
    let rehearsal = Rehearsal::start(echo, |tanuki| tanuki.plugin(Memory)).await;
    let bot = rehearsal.add_bot("scout").await;

    say(&rehearsal, &bot, "lobby", false).await;
    say(&rehearsal, &bot, "hall", false).await;
    close(&rehearsal, "lobby").await;
    rehearsal.settle().await;
    say(&rehearsal, &bot, "lobby", true).await;

    let expected =
        [messages("hall", PUBLIC_MEMORY_ACTOR, 2), messages("lobby", &room_actor("lobby"), 4)].concat();
    assert_eq!(recorded(&rehearsal).await, expected);

    rehearsal.stop().await;
}

#[tokio::test]
async fn a_message_still_marked_public_is_recorded_as_private() {
    let rehearsal = Rehearsal::start(echo, |tanuki| tanuki.plugin(Memory)).await;
    let bot = rehearsal.add_bot("scout").await;

    close(&rehearsal, "lobby").await;
    rehearsal.settle().await;
    say(&rehearsal, &bot, "lobby", true).await;
    say(&rehearsal, &bot, "lobby", false).await;
    say(&rehearsal, &bot, "vault", false).await;

    let expected =
        [messages("lobby", &room_actor("lobby"), 4), messages("vault", PUBLIC_MEMORY_ACTOR, 2)].concat();
    assert_eq!(recorded(&rehearsal).await, expected);

    rehearsal.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turn_that_ends_after_its_conversation_turned_private_is_recorded_as_private() {
    let started = Arc::new(Semaphore::new(0));
    let (release, released) = mpsc::channel::<()>();
    let (starting, released) = (started.clone(), Mutex::new(released));
    let answer = move |turn: &HarnessTurn| {
        starting.add_permits(1);
        block_in_place(|| released.lock().unwrap().recv_timeout(PATIENCE)).unwrap();
        echo(&turn.text)
    };
    let rehearsal = Rehearsal::perform(answer, |tanuki| tanuki.plugin(Memory)).await;
    let bot = rehearsal.add_bot("scout").await;

    request_turn(&rehearsal.running, &bot, "lobby", false).await;
    timeout(PATIENCE, started.acquire()).await.expect("the turn never started").unwrap().forget();
    let closed = close(&rehearsal, "lobby").await;

    let find = "SELECT EXISTS (SELECT FROM event_reactions WHERE event_id = $1)";
    let waited = timeout(PATIENCE, async {
        while query_scalar::<_, bool>(find)
            .bind(closed)
            .fetch_one(scope(&rehearsal.running).db())
            .await
            .unwrap()
        {
            sleep(Duration::from_millis(50)).await;
        }
    });
    waited.await.expect("the room was never closed");

    release.send(()).unwrap();
    settle(&rehearsal).await;
    assert_eq!(recorded(&rehearsal).await, messages("lobby", &room_actor("lobby"), 2));

    rehearsal.stop().await;
}
