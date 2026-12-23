use std::sync::LazyLock;
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine};
use regex::Regex;

pub const WORKING_DIRECTORY: &str = "/opt/amazon/genesis1p-tools/var";
const KILL_AFTER_SECONDS: u64 = 2;

static RESULT: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new("TANUKI:([0-9]+):([A-Za-z0-9+/=]*):([A-Za-z0-9+/=]*)").ok());

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandOutput {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub fn framed(script: &str, limit: Option<Duration>, marker: &str) -> String {
    let limit = limit
        .map(|limit| format!("timeout -k {KILL_AFTER_SECONDS} {} ", limit.as_secs()))
        .unwrap_or_default();

    format!(
        "out=$(mktemp) && err=$(mktemp) || exit 1; \
         cd {WORKING_DIRECTORY} && {{ setsid {limit}sh -c {script} >\"$out\" 2>\"$err\" </dev/null & \
         echo $! > {marker}.pid; wait $!; }}; code=$?; rm -f {marker}.pid; \
         printf \"TANUKI:%s:%s:%s\\n\" \"$code\" \"$(base64 -w0 \"$out\")\" \"$(base64 -w0 \"$err\")\"; \
         rm -f \"$out\" \"$err\"; exit 0",
        script = quoted(script),
    )
}

pub fn killing(marker: &str) -> String {
    format!("kill -s KILL -- -\"$(cat {marker}.pid)\" 2>/dev/null; rm -f {marker}.pid")
}

pub fn parsed(output: &str) -> Option<CommandOutput> {
    let found = RESULT.as_ref()?.captures(output)?;

    Some(CommandOutput {
        code: found[1].parse().ok()?,
        stdout: BASE64_STANDARD.decode(&found[2]).ok()?,
        stderr: BASE64_STANDARD.decode(&found[3]).ok()?,
    })
}

pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}
