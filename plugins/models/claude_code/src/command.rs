use std::path::Path;

use serde_json::json;
use tanuki_provider::programs::{Opening, isolated};
use tanuki_provider::{BotThinking, ModelError};
use tokio::process::Command;

pub const SERVER: &str = "tanuki";

const FLAGS: [&str; 13] = [
    "--print",
    "--verbose",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--include-partial-messages",
    "--no-session-persistence",
    "--disable-slash-commands",
    "--strict-mcp-config",
    "--setting-sources=",
    "--tools=",
    "--permission-mode=dontAsk",
];
const VARIABLES: [(&str, &str); 8] = [
    ("CLAUDE_CODE_AUTO_CONNECT_IDE", "0"),
    ("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1"),
    ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
    ("DISABLE_AUTO_COMPACT", "1"),
    ("ENABLE_CLAUDEAI_MCP_SERVERS", "0"),
    ("ENABLE_TOOL_SEARCH", "false"),
    ("MAX_MCP_OUTPUT_TOKENS", "1000000"),
    ("MCP_TOOL_TIMEOUT", "86400000"),
];

pub fn claude(program: &Path, home: &Path) -> Command {
    let mut command = isolated(program);
    command.env("CLAUDE_CONFIG_DIR", home).env("DISABLE_AUTOUPDATER", "1").current_dir(home);
    command
}

pub fn conversation(program: &Path, home: &Path, folder: &Path) -> Command {
    let settings = json!({
        "autoMemoryEnabled": false,
        "claudeMdExcludes": ["**/CLAUDE.md", "**/AGENTS.md", "**/.claude/rules/**"],
        "disableAllHooks": true,
        "includeGitInstructions": false,
        "permissions": { "deny": ["Read"] },
    });
    let mut command = claude(program, home);
    command.current_dir(folder).args(FLAGS).arg("--settings").arg(settings.to_string()).envs(VARIABLES);

    command
}

pub fn open(command: &mut Command, opening: &Opening, instructions: &Path) -> Result<(), ModelError> {
    let is_model = opening.model.starts_with(|first: char| first.is_ascii_alphanumeric());
    if !is_model {
        return Err(ModelError::Unknown(opening.model.clone()));
    }

    let servers = json!({ "mcpServers": { SERVER: { "type": "sdk", "name": SERVER } } });
    let effort = match opening.thinking {
        BotThinking::Fast => "low",
        BotThinking::Deep => "high",
    };
    command
        .arg(format!("--mcp-config={servers}"))
        .arg(format!("--allowedTools=mcp__{SERVER}__*"))
        .arg(format!("--model={}", opening.model))
        .arg(format!("--effort={effort}"))
        .arg("--system-prompt-file")
        .arg(instructions);

    Ok(())
}
