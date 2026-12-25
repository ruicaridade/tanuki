use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, Permissions};
use std::num::NonZeroU32;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use axum::Router;
use serde_json::Value;
use tanuki_protocol::{Assignment, BotThinking, Placement, VERSION};
use tokio::net::TcpListener;
use uuid::Uuid;

pub const TOKEN: &str = "pool-token-with-at-least-32-characters";
pub const LEASE: &str = "lease-of-this-turn";
pub const TOOLS_TOKEN: &str = "tools-token-of-this-turn";
pub const MODEL: &str = "eu.anthropic.claude-sonnet-5-v1:0";

pub async fn listen(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    format!("http://{address}")
}

pub fn assignment(runtime: &str, tools: &[&str]) -> Assignment {
    Assignment {
        skills: BTreeMap::new(),
        placement: Placement::default(),
        version: VERSION,
        runtime: runtime.to_owned(),
        execution: Uuid::now_v7(),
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
        workspace: false,
        sends_messages: false,
        output_schema: None,
        timeout: 20.0,
        request_limit: NonZeroU32::new(10).unwrap(),
    }
}

pub fn script(folder: &Path, name: &str, body: &str) -> PathBuf {
    let path = folder.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
    fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();

    path
}
