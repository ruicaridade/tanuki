use std::error::Error as StandardError;

use aws_sdk_bedrockagentcore::error::{DisplayErrorContext, ProvideErrorMetadata};
use playwright_rs::Error as PlaywrightError;
use tanuki::prelude::*;

const STALE_REFERENCE: &str = "Invalid frame in aria-ref";
const STACK_TRACE: &str = " \n ";

#[derive(Debug, thiserror::Error, Failure)]
pub enum BrowserError {
    #[error("{reason}")]
    #[failure(name = "BrowserActionError")]
    Action { reason: String },
    #[error("the page changed since that snapshot; call read_page for fresh refs")]
    #[failure(name = "BrowserActionError")]
    Stale,
    #[error("no element has ref {reference}; call read_page for fresh refs")]
    #[failure(name = "BrowserActionError")]
    NoElement { reference: String },
    #[error("{address} isn't a public web address; open another page")]
    #[failure(name = "BrowserActionError")]
    NotPublic { address: String },
    #[error("there is no earlier page to go back to")]
    #[failure(name = "BrowserActionError")]
    NoEarlierPage,
    #[error("no AWS credentials are available for the browser")]
    #[failure(name = "BrowserActionError")]
    NoCredentials,
    #[error("Amazon Bedrock AgentCore couldn't provide a browser: {reason}")]
    #[failure(name = "BrowserUnavailableError")]
    Unavailable { reason: String },
}

impl BrowserError {
    pub fn unavailable(error: impl StandardError + ProvideErrorMetadata) -> Self {
        let reason = match (error.message(), error.code()) {
            (Some(message), Some(code)) => format!("{message} ({code})"),
            _ => DisplayErrorContext(error).to_string(),
        };

        Self::Unavailable { reason }
    }

    pub fn unsigned(error: impl StandardError) -> Self {
        Self::Unavailable { reason: format!("the request couldn't be signed: {error}") }
    }
}

impl From<PlaywrightError> for BrowserError {
    fn from(error: PlaywrightError) -> Self {
        let reason = match error {
            PlaywrightError::Context(_, source) => return (*source).into(),
            PlaywrightError::ProtocolError(reason) | PlaywrightError::Timeout(reason) => reason,
            error => error.to_string(),
        };

        if reason.contains(STALE_REFERENCE) {
            return Self::Stale;
        }

        let message = reason.split(STACK_TRACE).next().unwrap_or_default();
        Self::Action { reason: message.to_owned() }
    }
}
