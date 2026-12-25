mod catalogue;
mod command;
mod failures;
mod provider;
mod server;
mod settings;
mod sign_in;
mod talk;
mod tools;

pub use provider::Codex;
pub use settings::CodexSettings;

tanuki_provider::provider!("codex", Codex::from_environment);
