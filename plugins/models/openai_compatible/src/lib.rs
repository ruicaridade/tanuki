mod chat;
mod listing;
mod provider;
mod rig;
mod settings;

pub use listing::ListingError;
pub use provider::{ConnectError, OpenAiCompatible};
pub use settings::{Api, OpenAiCompatibleSettings, SettingsError};

tanuki_provider::provider!("openai_compatible", OpenAiCompatible::from_environment);
