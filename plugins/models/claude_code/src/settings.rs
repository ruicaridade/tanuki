use std::path::PathBuf;

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub struct ClaudeCodeSettings {
    #[serde(default = "claude")]
    pub program: PathBuf,
    pub home: PathBuf,
}

fn claude() -> PathBuf {
    "claude".into()
}

impl ClaudeCodeSettings {
    pub fn from_environment() -> Result<Self, envy::Error> {
        envy::prefixed("TANUKI_CLAUDE_CODE_").from_env()
    }
}
