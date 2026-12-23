use std::time::Duration;

use rig_core::tool::{Tool, ToolContext, ToolExecutionError, args_schema};
use rig_tools::{OutputLimit, ShellArgs};
use serde_json::Value;

use super::frame::{CommandOutput, quoted};
use super::sandbox::Sandbox;
use crate::workspaces::WorkspaceError;

pub struct SandboxShell(pub Sandbox);

impl Tool for SandboxShell {
    const NAME: &'static str = "shell";
    type Args = ShellArgs;
    type Output = String;
    type Error = ToolExecutionError;

    fn description(&self) -> String {
        "Run a command with `sh` in the sandbox and get its output and exit code. Files stay between calls, \
         but variables and the current directory don't."
            .to_owned()
    }

    fn parameters(&self) -> Value {
        args_schema::<ShellArgs>()
    }

    async fn call(&self, _: &mut ToolContext, arguments: ShellArgs) -> Result<String, ToolExecutionError> {
        if arguments.timeout_secs == Some(0) {
            return Err(ToolExecutionError::invalid_args(
                "timeout_secs must be at least 1",
            ));
        }

        let script = match &arguments.cwd {
            Some(folder) => format!("cd -- {} || exit\n{}", quoted(folder), arguments.command),
            None => arguments.command,
        };
        let limit = arguments.timeout_secs.map(Duration::from_secs);

        match self.0.run(&script, limit).await {
            Ok(output) => Ok(shown(&output)),
            Err(error @ WorkspaceError::TimedOut(_)) => Err(ToolExecutionError::timeout(error.to_string())),
            Err(error) => Err(ToolExecutionError::from_error(error)),
        }
    }
}

fn shown(output: &CommandOutput) -> String {
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&String::from_utf8_lossy(&output.stderr));
    }

    let (kept, left_out) = OutputLimit::default().tail(&text);
    let note = match left_out {
        0 => String::new(),
        lines => format!("[{lines} earlier lines left out]\n"),
    };
    format!(
        "{note}{}\n[exit code {}]",
        kept.trim_end_matches('\n'),
        output.code
    )
}
