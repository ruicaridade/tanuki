use sqlx::{query, query_scalar};
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::prelude::*;
use tanuki_schedules::Schedules;
use tanuki_testing::rehearsal::{Rehearsal, echo};
use tanuki_testing::rooms::{RoomClosed, room_actor};
use tanuki_testing::{Tanuki, emit, scope};
use tanuki_workflows::Workflows;

async fn plan(rehearsal: &Rehearsal, conversation_keys: &[&str]) -> Uuid {
    let (scope, id) = (scope(&rehearsal.running), Uuid::now_v7());
    query(
        "INSERT INTO workflow_revisions (id, workflow_id, family_id, bot_id, user_id, visibility,
            conversation_keys, requests, plan, delegated)
        VALUES ($1, $1, $1, $1, $1, $2, $3, '{}', '{}', true)",
    )
    .bind(id)
    .bind(PUBLIC_MEMORY_ACTOR)
    .bind(conversation_keys)
    .execute(scope.db())
    .await
    .unwrap();
    scope.db().commit().await.unwrap();
    id
}

#[tokio::test]
async fn a_plan_follows_its_conversation_when_that_turns_private() {
    let assemble = |tanuki: Tanuki| tanuki.plugin(Schedules).plugin(Workflows::default());
    let rehearsal = Rehearsal::start(echo, assemble).await;
    let shared = plan(&rehearsal, &["rooms:hall:thread", "rooms:lobby:thread"]).await;
    let elsewhere = plan(&rehearsal, &["rooms:lobbyist:thread"]).await;

    emit(&rehearsal.running, RoomClosed { room: "lobby".to_owned() }).await;
    rehearsal.settle().await;

    let visibility = async |id: Uuid| {
        let find = "SELECT visibility FROM workflow_revisions WHERE id = $1";
        let scope = scope(&rehearsal.running);
        query_scalar::<_, String>(find).bind(id).fetch_one(scope.db()).await.unwrap()
    };
    assert_eq!(visibility(shared).await, room_actor("lobby"));
    assert_eq!(visibility(elsewhere).await, PUBLIC_MEMORY_ACTOR);
    rehearsal.stop().await;
}
