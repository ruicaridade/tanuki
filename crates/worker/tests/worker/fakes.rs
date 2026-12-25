use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::num::NonZeroU32;
use std::path::Path;

use axum::Router;
use serde_json::Value;
use tanuki_protocol::{Assignment, BotThinking, VERSION};
use tokio::net::TcpListener;
use uuid::Uuid;

pub const TOKEN: &str = "pool-token-with-at-least-32-characters";
pub const LEASE: &str = "lease-of-this-turn";
pub const TOOLS_TOKEN: &str = "tools-token-of-this-turn";
pub const MODEL: &str = "example-model";

pub async fn listen(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    format!("http://{address}")
}

pub fn assignment(runtime: &str, tools: &[&str]) -> Assignment {
    Assignment {
        skills: BTreeMap::new(),
        version: VERSION,
        runtime: runtime.to_owned(),
        execution: Uuid::now_v7(),
        bot: Uuid::now_v7(),
        lease: LEASE.to_owned(),
        tools_token: TOOLS_TOKEN.to_owned(),
        model: MODEL.to_owned(),
        session: "conversation-1".to_owned(),
        instructions: "Be brief.".to_owned(),
        text: "What's the weather?".to_owned(),
        state: Value::Null,
        resume: Value::Null,
        thinking: BotThinking::Fast,
        builtin_tools: tools.iter().map(|tool| (*tool).to_owned()).collect::<BTreeSet<_>>(),
        isolated: false,
        live: false,
        sends_messages: false,
        computer: false,
        output_schema: None,
        timeout: 20.0,
        request_limit: NonZeroU32::new(10).unwrap(),
    }
}

pub fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rig").join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}
