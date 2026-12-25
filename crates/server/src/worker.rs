use std::process::ExitCode;

#[cfg(feature = "bedrock")]
use tanuki_bedrock as _;
#[cfg(feature = "claude-code")]
use tanuki_claude_code as _;
#[cfg(feature = "codex")]
use tanuki_codex as _;
#[cfg(feature = "openai-compatible")]
use tanuki_openai_compatible as _;

#[tokio::main]
async fn main() -> ExitCode {
    tanuki_worker::run().await
}
