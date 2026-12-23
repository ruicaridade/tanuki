use thiserror::Error;

use crate::channel::ChannelError;
use crate::directory::DirectoryError;
use crate::harnesses::native::NativeError;
use crate::settings::SettingsError;
use crate::skills::SkillError;

pub type Result<Value, Failure = WorkerError> = std::result::Result<Value, Failure>;

#[derive(Debug, Error)]
pub enum WorkerError {
    #[error("the settings are invalid: {0}")]
    Settings(#[from] SettingsError),
    #[error(transparent)]
    Channel(#[from] ChannelError),
    #[error(transparent)]
    Directory(#[from] DirectoryError),
    #[error(transparent)]
    Skill(#[from] SkillError),
    #[error(transparent)]
    Native(#[from] NativeError),
    #[cfg(feature = "bedrock")]
    #[error(transparent)]
    Agent(#[from] crate::harnesses::pydantic_ai::AgentError),
    #[cfg(feature = "bedrock")]
    #[error(transparent)]
    Workspace(#[from] crate::workspaces::WorkspaceError),
    #[cfg(feature = "agentcore")]
    #[error(transparent)]
    AgentCore(#[from] crate::environments::agentcore::AgentCoreError),
    #[error("the assignment doesn't match the {0}")]
    Mismatch(&'static str),
    #[error("the turn ran out of time")]
    TimedOut,
    #[error("the worker was stopped")]
    Stopped,
}
