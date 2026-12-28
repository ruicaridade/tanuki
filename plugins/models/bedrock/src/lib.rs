mod chat;
mod choices;
mod listing;
mod provider;
mod python_sessions;
mod rig;
mod settings;
mod thinking;

pub use choices::{BedrockChoice, ReasoningStyle};
pub use provider::Bedrock;
pub use settings::{BedrockSettings, SettingsError, aws_configuration};

tanuki_provider::provider!("bedrock", Bedrock::from_environment);
