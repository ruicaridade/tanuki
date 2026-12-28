use serde_json::{Value, json};
use sqlx::{query, query_as, raw_sql};
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::prelude::*;
use tanuki::protocol::{HarnessMessage, MessagePart, MessageRole};
use tanuki::tool::{Participants, ToolOutput};
use tanuki_memory::Memory;
use tanuki_testing::{Database, Running, Shutdown, bot, scope, start, tool_context};

const REBUILD: &str = include_str!("../migrations/0003_speakers_and_public_tool_results.sql");

async fn converse(running: &Running, bot: &Bot, actor: &str) {
    let scope = scope(running);
    let context = ToolContext {
        participants: Participants::new(Some(Uuid::now_v7())),
        ..tool_context(&scope, bot, actor)
    };
    let used = HarnessMessage {
        role: MessageRole::Request,
        parts: vec![MessagePart::tool("read_mail", "salary spreadsheet")],
        raw: json!({ "result": "salary spreadsheet" }),
    };
    let messages = [
        HarnessMessage::text(MessageRole::Request, "salary question"),
        used,
        HarnessMessage::text(MessageRole::Response, "salary answer"),
    ];

    let plugin = running.context.registry.find("memory").unwrap();
    let turn = plugin.turn(&scope, &context).await.unwrap();
    (turn.finish.unwrap())(messages.into()).await.unwrap();
    scope.db().commit().await.unwrap();
}

async fn recall(running: &Running, bot: &Bot, actor: &str) -> Vec<(String, Value)> {
    let scope = scope(running);
    let context = tool_context(&scope, bot, actor);
    let plugin = running.context.registry.find("memory").unwrap();
    let turn = plugin.turn(&scope, &context).await.unwrap();
    let search = json!({ "query": "salary" });
    let ToolOutput::Text(found) = turn.tools[0].call(&context, "search_memory", search).await.unwrap() else {
        panic!("a search answers with text");
    };

    let found: Vec<Value> = serde_json::from_str(&found).unwrap();
    let mut found: Vec<_> = found
        .iter()
        .map(|found| (found["excerpt"].as_str().unwrap().replace("**", ""), found["said_by"].clone()))
        .collect();
    found.sort_by(|(text, _), (other, _)| text.cmp(other));
    found
}

#[tokio::test(flavor = "multi_thread")]
async fn public_memory_leaves_out_what_tools_returned_and_says_who_spoke() {
    let database = Database::create().await;
    let running = start(&database.url, |tanuki| tanuki.plugin(Memory)).await;
    let answer = ("salary answer".to_owned(), json!("bot"));
    let question = ("salary question".to_owned(), json!("person"));

    let public = bot("public");
    converse(&running, &public, PUBLIC_MEMORY_ACTOR).await;
    assert_eq!(recall(&running, &public, PUBLIC_MEMORY_ACTOR).await, [answer.clone(), question.clone()]);

    let private = bot("private");
    converse(&running, &private, "private").await;
    let found = recall(&running, &private, "private").await;
    assert_eq!(found.len(), 3);
    assert_eq!(found[2].0, "salary spreadsheet");

    let kept: (i64,) = query_as("SELECT count(*) FROM memory_messages WHERE message ? 'result'")
        .fetch_one(scope(&running).db())
        .await
        .unwrap();
    assert_eq!(kept.0, 2);
    running.stop(Shutdown::Drained).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn upgrading_takes_tool_results_out_of_public_text() {
    let database = Database::create().await;
    let running = start(&database.url, |tanuki| tanuki.plugin(Memory)).await;
    let scope = scope(&running);
    let current = json!({ "role": "user", "content": [
        { "type": "toolresult", "content": [{ "type": "text", "text": "secret" }] },
        { "type": "text", "text": "hello" },
        { "type": "image", "data": "aGk=" },
    ] });
    let former = json!({ "kind": "request", "parts": [
        { "part_kind": "tool-return", "content": "secret" },
        { "part_kind": "user-prompt", "content": ["hello", { "kind": "binary" }] },
    ] });
    let plain = json!({ "role": "user", "content": [{ "type": "text", "text": "untouched" }] });

    for (position, actor, message, expected) in [
        (0, PUBLIC_MEMORY_ACTOR, &current, "hello\n[attachment]"),
        (1, PUBLIC_MEMORY_ACTOR, &former, "hello\n[attachment]"),
        (2, PUBLIC_MEMORY_ACTOR, &plain, "stored"),
        (3, "private", &current, "stored"),
        (4, PUBLIC_MEMORY_ACTOR, &json!("a string"), "stored"),
    ] {
        let id = Uuid::now_v7();
        query(
            "INSERT INTO memory_messages
                (id, session_id, bot_id, memory_actor_id, position, role, text, message)
            VALUES ($1, 'session', $1, $2, $3, 'REQUEST', 'stored', $4)",
        )
        .bind(id)
        .bind(actor)
        .bind(position)
        .bind(message)
        .execute(scope.db())
        .await
        .unwrap();

        raw_sql(REBUILD).execute(scope.db()).await.unwrap();
        let (text,): (String,) = query_as("SELECT text FROM memory_messages WHERE id = $1")
            .bind(id)
            .fetch_one(scope.db())
            .await
            .unwrap();
        assert_eq!(text, expected, "{message}");
    }

    drop(scope);
    running.stop(Shutdown::Drained).await;
}
