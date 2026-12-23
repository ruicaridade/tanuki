use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine};
use tanuki::services::{Command, CommandOutput, WorkspaceError};

use crate::errors::failed;

const WORKING_DIRECTORY: &str = "/opt/amazon/genesis1p-tools/var";
const MARK: &str = "TANUKI:";
const KILL_AFTER_SECONDS: &str = "2";

pub fn framed(command: &Command, marker: &str) -> Result<String, WorkspaceError> {
    let words = limited(command)?;
    let run = shlex::try_join(words.iter().map(String::as_str)).map_err(|error| failed(error.to_string()))?;

    Ok(format!(
        "out=$(mktemp) && err=$(mktemp) || exit 1; \
         cd {WORKING_DIRECTORY} && {{ setsid {run} >\"$out\" 2>\"$err\" </dev/null & \
         echo $! > {marker}.pid; wait $!; }}; code=$?; rm -f {marker}.pid; \
         printf \"{MARK}%s:%s:%s\\n\" \"$code\" \"$(base64 -w0 \"$out\")\" \"$(base64 -w0 \"$err\")\"; \
         rm -f \"$out\" \"$err\"; exit 0"
    ))
}

pub fn killing(marker: &str) -> String {
    format!("kill -s KILL -- -\"$(cat {marker}.pid)\" 2>/dev/null; rm -f {marker}.pid")
}

pub fn parsed(output: &str) -> Option<CommandOutput> {
    let (_, frame) = output.split_once(MARK)?;
    let mut fields = frame.lines().next()?.splitn(3, ':');

    Some(CommandOutput {
        exit_code: fields.next()?.parse().ok()?,
        stdout: decoded(fields.next()?)?,
        stderr: decoded(fields.next()?)?,
    })
}

fn limited(command: &Command) -> Result<Vec<String>, WorkspaceError> {
    let mut words = Vec::new();

    if let Some(limit) = command.timeout {
        if limit == Duration::ZERO {
            return Err(failed("timeout must be a positive finite number"));
        }
        words.extend(["timeout", "-k", KILL_AFTER_SECONDS].map(str::to_owned));
        words.push(limit.as_secs_f64().to_string());
    }

    words.push("env".to_owned());
    for (name, value) in &command.environment {
        if !is_variable(name) {
            return Err(failed("environment variable names must be shell identifiers"));
        }
        words.push(format!("{name}={value}"));
    }

    words.extend_from_slice(&command.arguments);
    Ok(words)
}

fn is_variable(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && name.chars().all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn decoded(text: &str) -> Option<String> {
    let bytes = BASE64_STANDARD.decode(text).ok()?;

    Some(String::from_utf8_lossy(&bytes).into_owned())
}
