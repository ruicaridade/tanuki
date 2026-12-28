mod accounts;
mod chat;
mod error;
mod history;
mod linked;
mod message;
mod model;
mod price;
#[cfg(feature = "programs")]
pub mod programs;
mod summary;
mod unversioned;

pub use accounts::{Accounts, SignInError, SignInPage};
pub use chat::{Chat, ChatReply, ChatRequest, Stop, ToolAnnotations, ToolDefinition, Usage};
pub use error::ModelError;
pub use history::{Checkpoint, Session};
pub use linked::{LinkedProvider, SetupError};
pub use message::{AssistantContent, AssistantMessage, Message, ToolCall, ToolResult, UserContent};
pub use model::{ChatModel, UNKNOWN_CONTEXT_WINDOW};
pub use price::Price;
pub use summary::Summary;

pub use async_trait::async_trait;
pub use inventory;
pub use rust_decimal::Decimal;
pub use tanuki_protocol::{
    AccountKind, Image, ImageData, ImageType, ModelChoice, OFFERED_MODELS, SignInMethod, SignInStep,
    ThinkingLevel, ToolContent, TurnUsage,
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
