use serde_json::{Value, json};
use tanuki::prelude::*;
use tanuki::tool::ToolOutput;
use tanuki_outcomes::Outcomes;
use tanuki_testing::rehearsal::{Rehearsal, echo};
use tanuki_testing::rooms::{RoomClosed, room_actor};
use tanuki_testing::{emit, request_turn, tool_context};

async fn call(rehearsal: &Rehearsal, bot: &Bot, request: &Occurrence, tool: &str, arguments: Value) -> Value {
    let scope = Scope::open(rehearsal.running.context.container.clone(), Some(request.clone()));
    let actor = request.on::<BotTurnRequested>().unwrap().memory_actor_id.clone();
    let context = tool_context(&scope, bot, &actor);
    let turn = Outcomes.turn(&scope, &context).await.unwrap();
    let answer = turn.tools[0].call(&context, tool, arguments).await.unwrap();
    scope.db().commit().await.unwrap();

    match answer {
        ToolOutput::Text(text) => serde_json::from_str(&text).unwrap(),
        ToolOutput::Image(_) => panic!("{tool} answers with text"),
    }
}

async fn subjects(rehearsal: &Rehearsal, bot: &Bot, request: &Occurrence) -> Vec<String> {
    let found = call(rehearsal, bot, request, "search_outcomes", json!({})).await;
    let subjects = found.as_array().unwrap().iter().map(|found| found["subject"].as_str().unwrap());
    let mut subjects: Vec<_> = subjects.map(str::to_owned).collect();
    subjects.sort();
    subjects
}

#[tokio::test]
async fn outcomes_follow_a_conversation_that_turns_private() {
    let rehearsal = Rehearsal::start(echo, |tanuki| tanuki.plugin(Outcomes)).await;
    let bot = rehearsal.add_bot("scout").await;
    let lobby = request_turn(&rehearsal.running, &bot, "lobby", false).await;
    let hall = request_turn(&rehearsal.running, &bot, "hall", false).await;
    let expected = |subject: &str| json!({ "subject": subject, "expectation": "It ends well" });

    let before = call(&rehearsal, &bot, &lobby, "track_outcome", expected("before")).await;
    call(&rehearsal, &bot, &hall, "track_outcome", expected("elsewhere")).await;
    assert_eq!(subjects(&rehearsal, &bot, &hall).await, ["before", "elsewhere"]);

    emit(&rehearsal.running, RoomClosed { room: "lobby".to_owned() }).await;
    rehearsal.settle().await;
    call(&rehearsal, &bot, &lobby, "track_outcome", expected("during")).await;
    let observed = json!({ "outcome_id": before["id"], "result": "succeeded", "observation": "It did" });
    call(&rehearsal, &bot, &lobby, "record_outcome", observed).await;

    let inside = request_turn(&rehearsal.running, &bot, "lobby", true).await;
    let actor = inside.on::<BotTurnRequested>().unwrap().memory_actor_id.clone();
    assert_eq!(actor, room_actor("lobby"));
    assert_eq!(subjects(&rehearsal, &bot, &hall).await, ["elsewhere"]);
    assert_eq!(subjects(&rehearsal, &bot, &inside).await, ["before", "during", "elsewhere"]);

    rehearsal.settle().await;
    rehearsal.stop().await;
}
