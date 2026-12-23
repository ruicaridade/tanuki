use std::time::Duration;

use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::services::Visibility;
use tanuki_testing::rehearsal::{Rehearsal, echo};
use tanuki_testing::rooms::{RoomClosed, room_actor};
use tanuki_testing::{emit, scope};

#[tokio::test]
async fn a_narrowed_conversation_stays_private_and_waits_for_whoever_is_storing() {
    let rehearsal = Rehearsal::start(echo, |tanuki| tanuki).await;
    let storing = scope(&rehearsal.running);
    let visibility = storing.get::<dyn Visibility>().await.unwrap();
    let key = "rooms:lobby:thread";

    assert_eq!(visibility.settle_actor(key, PUBLIC_MEMORY_ACTOR).await.unwrap(), PUBLIC_MEMORY_ACTOR);

    emit(&rehearsal.running, RoomClosed { room: "lobby".to_owned() }).await;
    let early = tokio::time::timeout(Duration::from_secs(2), rehearsal.settle()).await;
    assert!(early.is_err(), "the room closed while something was being stored as public");

    storing.db().commit().await.unwrap();
    rehearsal.settle().await;

    let actor = async |key, actor| visibility.settle_actor(key, actor).await.unwrap();
    assert_eq!(actor(key, PUBLIC_MEMORY_ACTOR).await, room_actor("lobby"));
    assert_eq!(actor(key, "private-elsewhere").await, "private-elsewhere");
    assert_eq!(actor("rooms:lobbyist:thread", PUBLIC_MEMORY_ACTOR).await, PUBLIC_MEMORY_ACTOR);

    storing.db().rollback().await.unwrap();
    rehearsal.stop().await;
}
