use rig_agent::run::PromptError;
use rig_core::tool::ToolExecutionError;
use rig_rmcp::McpClientError;
use tanuki_provider::ModelError;
use thiserror::Error;

use crate::channel::ChannelError;
use crate::skills::SkillError;

const LONGEST_REASON: usize = 500;
const LONGEST_MODEL: usize = 200;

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
    ToolCall(String),
    #[error("a tool couldn't be prepared: {0}")]
    Toolbox(#[from] Box<ToolExecutionError>),
    #[error("the turn couldn't go on: {0}")]
    Run(Box<PromptError>),
    #[error("the saved conversation can't be read or written: {0}")]
    History(#[from] serde_json::Error),
    #[error("the turn reached its limit of {0} model requests")]
    RequestLimit(u64),
    #[error("the turn has nothing to answer")]
    NoPrompt,
    #[error("Rig returned a kind of tool call this worker doesn't know")]
    UnknownCall,
    #[error("the model gave no answer")]
    Silent,
}

impl From<PromptError> for AgentError {
    fn from(error: PromptError) -> Self {
        Self::Run(Box::new(error))
    }
}

impl AgentError {
    pub fn is_permanent(&self) -> bool {
        match self {
            Self::RequestLimit(_) | Self::NoPrompt => true,
            Self::Model(error) => error.is_permanent(),
            _ => false,
        }
    }

    pub fn told(&self) -> Option<String> {
        match self {
            Self::Model(ModelError::Refused(reason)) => Some(reason.chars().take(LONGEST_REASON).collect()),
            Self::Model(ModelError::Unknown(model)) => {
                let model: String = model.chars().take(LONGEST_MODEL).collect();
                Some(format!(
                    "The model {model} isn't available from its provider, so choose another for this bot"
                ))
            }
            _ => None,
        }
    }
}
