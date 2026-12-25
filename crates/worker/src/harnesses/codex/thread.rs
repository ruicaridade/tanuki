use serde::Deserialize;
use serde_json::{Map, Value, json};
use tanuki_protocol::{Assignment, COMPUTER_HOME, COMPUTER_PROGRAM, TOOLS_SOCKET_VARIABLE};

use crate::channel::Channel;
use crate::harnesses::codex::PROGRAM;
use crate::harnesses::codex::server::Server;
use crate::harnesses::native::{Desk, NativeError};

#[derive(Deserialize)]
struct Reference {
    id: String,
}

pub struct Turn {
    pub thread: String,
    pub id: String,
}

pub fn prompt(text: &str) -> Value {
    json!([{"type": "text", "text": text, "text_elements": []}])
}

pub async fn begin(server: &mut Server, channel: &Channel, desk: &Desk) -> Result<Turn, NativeError> {
    let job = channel.assignment();

    let mut params = json!({
        "model": job.model,
        "cwd": COMPUTER_HOME,
        "approvalPolicy": "never",
        "developerInstructions": desk.instructions,
        "sandbox": sandbox(job),
        "config": config(job),
    });
    let method = match &desk.session {
        Some(thread) => {
            params["threadId"] = thread.clone().into();
            "thread/resume"
        }
        None => {
            if job.isolated {
                params["ephemeral"] = true.into();
            }
            "thread/start"
        }
    };
    let thread = reference(server, method, params, "thread").await?;

    let params = json!({"threadId": thread, "input": prompt(&job.text), "outputSchema": job.output_schema});
    let id = reference(server, "turn/start", params, "turn").await?;

    server.request_when_dropped("turn/interrupt", json!({"threadId": thread, "turnId": id}))?;
    Ok(Turn { thread, id })
}

async fn reference(
    server: &mut Server,
    method: &'static str,
    params: Value,
    field: &str,
) -> Result<String, NativeError> {
    let mut response = server.request(method, params).await?;

    Reference::deserialize(response[field].take())
        .map(|reference| reference.id)
        .map_err(|_| NativeError::Rejected { program: PROGRAM, method })
}

fn sandbox(job: &Assignment) -> &'static str {
    let writes = ["edit", "write", "shell"].iter().any(|tool| job.builtin_tools.contains(*tool));

    if writes { "danger-full-access" } else { "read-only" }
}

fn config(job: &Assignment) -> Map<String, Value> {
    let has = |tool: &str| job.builtin_tools.contains(tool);

    let mut config = Map::from_iter([
        ("features.shell_tool".to_owned(), has("shell").into()),
        ("features.apps".to_owned(), false.into()),
        ("features.plugins".to_owned(), false.into()),
        ("features.multi_agent".to_owned(), has("subagent").into()),
        ("web_search".to_owned(), if has("web_fetch") { "live" } else { "disabled" }.into()),
        ("projects".to_owned(), json!({COMPUTER_HOME: {"trust_level": "untrusted"}})),
    ]);
    if !job.isolated {
        config.insert(
            "mcp_servers.tanuki".to_owned(),
            json!({
                "command": COMPUTER_PROGRAM,
                "args": ["tools"],
                "env_vars": [TOOLS_SOCKET_VARIABLE],
                "default_tools_approval_mode": "approve",
                "required": true,
            }),
        );
    }

    config
}
