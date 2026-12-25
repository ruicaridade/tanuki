mod command;
mod failures;
mod install;
mod messages;
mod provider;
mod settings;
mod sign_in;
mod talk;

pub use install::{InstallError, install};
pub use provider::ClaudeCode;
pub use settings::ClaudeCodeSettings;

tanuki_provider::provider!("claude_code", ClaudeCode::from_environment);
