use std::path::Path;

use serde_json::json;
use tanuki_provider::programs::isolated;
use tokio::process::Command;

const LEFT_OUT: [&str; 32] = [
    "apps",
    "browser_annotation_api",
    "browser_use",
    "browser_use_external",
    "browser_use_full_cdp_access",
    "code_mode_host",
    "computer_use",
    "daemon_auto_start",
    "goals",
    "hooks",
    "image_generation",
    "in_app_browser",
    "in_app_chat",
    "in_app_dictation",
    "in_app_local_automation",
    "in_app_updates",
    "in_app_voice",
    "memories",
    "multi_agent",
    "multi_agent_v2",
    "plugin_sharing",
    "plugins",
    "remote_plugin",
    "shell_snapshot",
    "shell_tool",
    "skill_mcp_dependency_install",
    "skill_search",
    "sleep_tool",
    "tool_suggest",
    "unified_exec",
    "view_image",
    "workspace_dependencies",
];
const SETTINGS: [&str; 13] = [
    "analytics.enabled=false",
    "check_for_update_on_startup=false",
    "history.persistence=\"none\"",
    "include_apps_instructions=false",
    "include_collaboration_mode_instructions=false",
    "include_environment_context=false",
    "include_permissions_instructions=false",
    "project_doc_max_bytes=0",
    "skills.bundled.enabled=false",
    "skills.include_instructions=false",
    "thread_unload_delay_secs=0",
    "tools.experimental_request_user_input.enabled=false",
    "web_search=\"disabled\"",
];

pub fn codex(program: &Path, home: &Path) -> Command {
    let mut command = isolated(program);
    command.env("CODEX_HOME", home).current_dir(home).args(["-c", "cli_auth_credentials_store=\"file\""]);
    command
}

pub fn conversation(program: &Path, home: &Path, folder: &Path, catalogue: &Path) -> Command {
    let mut command = codex(program, home);
    command.current_dir(folder).arg("app-server");

    for feature in LEFT_OUT {
        command.args(["--disable", feature]);
    }
    for setting in SETTINGS {
        command.args(["-c", setting]);
    }
    command.arg("-c").arg(format!("model_catalog_json={}", json!(catalogue)));

    command
}
