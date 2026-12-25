use std::path::PathBuf;

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub struct CodexSettings {
    #[serde(default = "codex")]
    pub program: PathBuf,
    pub home: PathBuf,
}

fn codex() -> PathBuf {
    "codex".into()
}

impl CodexSettings {
    pub fn from_environment() -> Result<Self, envy::Error> {
        envy::prefixed("TANUKI_CODEX_").from_env()
    }
}
