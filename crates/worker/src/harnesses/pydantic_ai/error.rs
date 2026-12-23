use rig_core::tool::ToolExecutionError;
use rig_rmcp::McpClientError;
use rmcp::ServiceError;
use thiserror::Error;

use crate::channel::ChannelError;
use crate::models::ModelError;
use crate::skills::SkillError;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error(transparent)]
    Channel(#[from] ChannelError),
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error(transparent)]
    Skill(#[from] SkillError),
    #[error("Core's tools couldn't be listed: {0}")]
    Tools(#[from] Box<McpClientError>),
    #[error("a call to one of Core's tools was cut off: {0}")]
    ToolCall(#[from] Box<ServiceError>),
    #[error("a tool couldn't be prepared: {0}")]
    Toolbox(#[from] Box<ToolExecutionError>),
    #[error("the saved conversation can't be read or written: {0}")]
    History(#[from] serde_json::Error),
    #[error("the turn reached its limit of {0} model requests")]
    RequestLimit(u64),
    #[error("the turn has nothing to answer")]
    NoPrompt,
    #[error("the model gave no answer")]
    Silent,
}

impl AgentError {
    pub fn is_permanent(&self) -> bool {
        match self {
            Self::RequestLimit(_) | Self::NoPrompt => true,
            Self::Model(error) => error.is_permanent(),
            _ => false,
        }
    }
}
