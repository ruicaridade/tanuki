mod accounts;
mod history;
mod linked;
mod model;
mod price;
#[cfg(feature = "programs")]
pub mod programs;
mod thinking;

pub use accounts::{Accounts, SignInError, SignInPage};
pub use history::{Checkpoint, Session};
pub use linked::{LinkedProvider, SetupError};
pub use model::{Chat, ChatModel, ModelError, UNKNOWN_CONTEXT_WINDOW};
pub use price::Price;
pub use thinking::{effort, with_efforts};

pub use async_trait::async_trait;
pub use inventory;
pub use rig_core;
pub use rust_decimal::Decimal;
pub use tanuki_protocol::{
    AccountKind, ModelChoice, OFFERED_MODELS, SignInMethod, SignInStep, ThinkingLevel, TurnUsage,
};
pub use uuid::Uuid;

use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug)]
pub struct ModelRequest<'a> {
    pub model: &'a str,
    pub thinking: Option<&'a ThinkingLevel>,
    pub bot: Uuid,
}

#[async_trait]
pub trait Provider: Send + Sync {
    async fn models(&self) -> Result<Vec<ModelChoice>, SetupError> {
        Ok(Vec::new())
    }

    fn takes_unlisted(&self) -> bool {
        false
    }

    fn select(&self, wanted: ModelRequest<'_>) -> Result<ChatModel, ModelError>;

    fn accounts(&self) -> Option<&dyn Accounts> {
        None
    }

    fn open_session(&self, saved: &Value) -> Result<Session, serde_json::Error> {
        Session::deserialize(saved)
    }

    fn open_checkpoint(&self, saved: &Value) -> Result<Checkpoint, serde_json::Error> {
        Checkpoint::deserialize(saved)
    }
}
