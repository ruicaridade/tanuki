use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use serde_json::json;
use tokio::process::Command;

use crate::channel::Channel;
use crate::harnesses::native::{Desk, child, session};
use crate::skills::SkillError;

const PLUGIN: &str = "tanuki";
const CORE_TOOLS: &str = "mcp__tanuki__*";
const BACKGROUND_TASKS_OFF: &str = "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS";
const PARENT_VARIABLES: [&str; 2] = ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT"];

pub fn skills(desk: &Desk) -> Result<Vec<String>, SkillError> {
    let names = desk.skills.names();
    if names.is_empty() {
        return Ok(Vec::new());
    }

    let manifest = desk.skills.folder().join(".claude-plugin");
    fs::create_dir(&manifest)?;
    fs::write(manifest.join("plugin.json"), json!({"name": PLUGIN}).to_string())?;

    Ok(names.iter().map(|name| format!("{PLUGIN}:{name}")).collect())
}

pub fn build(executable: &Path, channel: &Channel, desk: &Desk, skills: &[String]) -> io::Result<Command> {
    let job = channel.assignment();
    let mut command = child(executable, &desk.folder);
    for variable in PARENT_VARIABLES {
        command.env_remove(variable);
    }
    command.env(BACKGROUND_TASKS_OFF, "1");

    let mut tools: Vec<&str> = job.builtin_tools.iter().flat_map(|tool| names(tool)).copied().collect();
    if !skills.is_empty() {
        tools.push("Skill");
    }

    command
        .args(["--print", "--verbose"])
        .args(["--input-format", "stream-json", "--output-format", "stream-json"])
        .arg(format!("--system-prompt={}", desk.shared.instructions))
        .arg(format!("--model={}", job.model))
        .arg(format!("--max-turns={}", job.request_limit))
        .arg(format!("--tools={}", tools.join(",")))
        .args(["--permission-mode=dontAsk", "--strict-mcp-config", "--setting-sources="]);

    if job.live {
        command.arg("--include-partial-messages");
    }

    let mut allowed: Vec<String> = skills.iter().map(|skill| format!("Skill({skill})")).collect();
    if !job.isolated {
        allowed.extend(tools.into_iter().chain([CORE_TOOLS]).map(str::to_owned));
        let connections = desk.skills.folder().join("connections.json");
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&connections)?;
        file.write_all(servers(channel).as_bytes())?;
        command.arg(format!("--mcp-config={}", connections.display()));
    }
    if !allowed.is_empty() {
        command.arg(format!("--allowedTools={}", allowed.join(",")));
    }
    if !skills.is_empty() {
        command.arg(format!("--plugin-dir={}", desk.skills.folder().display()));
    }
    if let Some(session) = session(job) {
        command.arg(format!("--resume={session}"));
    }
    if let Some(schema) = &job.output_schema {
        command.arg(format!("--json-schema={schema}"));
    }

    Ok(command)
}

fn servers(channel: &Channel) -> String {
    let server = json!({
        "type": "http",
        "url": channel.mcp_url(),
        "headers": {"Authorization": format!("Bearer {}", channel.assignment().tools_token)},
    });

    json!({"mcpServers": {"tanuki": server}}).to_string()
}

fn names(tool: &str) -> &'static [&'static str] {
    match tool {
        "read" => &["Read", "Glob", "Grep"],
        "edit" => &["Edit"],
        "write" => &["Write"],
        "shell" => &["Bash"],
        "web_fetch" => &["WebFetch"],
        "todo_write" => &["TodoWrite"],
        "subagent" => &["Agent"],
        _ => &[],
    }
}
