use std::error::Error as StandardError;
use std::time::Duration;

use aws_sdk_bedrockagentcore::error::{DisplayErrorContext, ProvideErrorMetadata};
use tanuki::prelude::*;
use tanuki::services::WorkspaceError;

#[derive(Debug, thiserror::Error, Failure)]
pub enum CodeInterpreterError {
    #[error("code interpreter '{name}' couldn't be made ready: {reason}")]
    #[failure(name = "CodeInterpreterProvisionError")]
    Provision { name: String, reason: String },
}

pub fn failed(reason: impl Into<String>) -> WorkspaceError {
    WorkspaceError::Failed { reason: reason.into() }
}

pub fn gone(session: &str) -> WorkspaceError {
    WorkspaceError::Unavailable { reason: format!("sandbox session {session} is gone") }
}

pub fn timed_out(limit: Duration, stdout: String, stderr: String) -> WorkspaceError {
    let message = format!("the command ran longer than {} seconds", limit.as_secs_f64());

    WorkspaceError::Timeout { message, stdout, stderr }
}

pub fn explained(error: &(impl StandardError + ProvideErrorMetadata)) -> String {
    error
        .code()
        .or_else(|| error.message())
        .map_or_else(|| DisplayErrorContext(error).to_string(), str::to_owned)
}
