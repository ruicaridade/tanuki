use tanuki_provider::SetupError;
use thiserror::Error;

use crate::channel::ChannelError;
use crate::computer::ComputerError;
use crate::harness::AgentError;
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
    Computer(#[from] ComputerError),
    #[error(transparent)]
    Skill(#[from] SkillError),
    #[error(transparent)]
    Agent(#[from] AgentError),
    #[error(transparent)]
    Provider(#[from] SetupError),
    #[error("the assignment doesn't match the {0}")]
    Mismatch(&'static str),
    #[error("the turn ran out of time")]
    TimedOut,
    #[error("the worker was stopped")]
    Stopped,
}
