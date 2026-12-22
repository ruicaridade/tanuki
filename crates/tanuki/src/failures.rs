use reqwest::{Response, StatusCode};

use crate::error::{Error, Failure};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteOutcome {
    Uncertain,
    Unavailable,
    Refused,
}

impl WriteOutcome {
    pub fn unanswered(error: &reqwest::Error) -> Self {
        if error.is_connect() || error.is_builder() {
            Self::Unavailable
        } else {
            Self::Uncertain
        }
    }

    pub fn answered(status: StatusCode) -> Self {
        match status.as_u16() {
            403 | 429 => Self::Unavailable,
            400 | 401 | 404 | 410 | 413 | 422 => Self::Refused,
            _ => Self::Uncertain,
        }
    }
}

#[derive(Debug, thiserror::Error, Failure)]
pub enum WriteError {
    #[error("{service} may have received the request: {reason}")]
    #[failure(permanent, name = "WriteUncertainError")]
    Uncertain { service: &'static str, reason: String },
    #[error("{service} is unavailable: {reason}")]
    #[failure(unwritten, name = "WriteUnavailableError")]
    Unavailable { service: &'static str, reason: String },
    #[error("{service} refused the request: {reason}")]
    #[failure(unwritten, permanent, name = "WriteRefusedError")]
    Refused { service: &'static str, reason: String },
}

impl WriteError {
    pub fn new(service: &'static str, outcome: WriteOutcome, reason: impl Into<String>) -> Self {
        let reason = reason.into();

        match outcome {
            WriteOutcome::Uncertain => Self::Uncertain { service, reason },
            WriteOutcome::Unavailable => Self::Unavailable { service, reason },
            WriteOutcome::Refused => Self::Refused { service, reason },
        }
    }

    pub async fn check(
        service: &'static str,
        sent: std::result::Result<Response, reqwest::Error>,
    ) -> Result<Response, Error> {
        let response = sent.map_err(|error| {
            Self::new(
                service,
                WriteOutcome::unanswered(&error),
                error.without_url().to_string(),
            )
        })?;
        let status = response.status();

        if status.is_success() {
            return Ok(response);
        }

        let reason = response.text().await.unwrap_or_default();
        let reason = format!("{status} {}", reason.chars().take(500).collect::<String>());
        Err(Self::new(service, WriteOutcome::answered(status), reason).into())
    }
}
