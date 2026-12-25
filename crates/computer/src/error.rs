use std::io;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use thiserror::Error;

use crate::browser::BrowserError;

pub type Result<T, E = ComputerError> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum ComputerError {
    #[error("{0}")]
    Refused(String),
    #[error("the token isn't valid")]
    Token,
    #[error("there is no such job")]
    UnknownJob,
    #[error("there is no such tool")]
    UnknownTool,
    #[error("it doesn't exist")]
    Missing,
    #[error("too many commands are running on this computer")]
    Busy,
    #[error("the computer can still reach {0}, which its network policy must block")]
    Unguarded(String),
    #[error("the computer hasn't finished checking its network")]
    Checking,
    #[error("the computer is shutting down")]
    Leaving,
    #[error("the stream continues at {0}")]
    Offset(u64),
    #[error("the computer's disk is full")]
    DiskFull,
    #[error("a person has control of the browser")]
    Held,
    #[error("{0}")]
    Browser(#[from] BrowserError),
    #[error("{0}")]
    Io(#[from] io::Error),
}

impl ComputerError {
    const fn status(&self) -> StatusCode {
        match self {
            Self::Refused(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Token => StatusCode::UNAUTHORIZED,
            Self::UnknownJob | Self::UnknownTool | Self::Missing => StatusCode::NOT_FOUND,
            Self::Busy => StatusCode::TOO_MANY_REQUESTS,
            Self::Unguarded(_) | Self::Checking | Self::Leaving => StatusCode::SERVICE_UNAVAILABLE,
            Self::Offset(_) => StatusCode::CONFLICT,
            Self::Held => StatusCode::LOCKED,
            Self::Browser(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::DiskFull => StatusCode::INSUFFICIENT_STORAGE,
            Self::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for ComputerError {
    fn into_response(self) -> Response {
        let status = match &self {
            Self::Io(error) if error.kind() == io::ErrorKind::StorageFull => StatusCode::INSUFFICIENT_STORAGE,
            error => error.status(),
        };

        (status, self.to_string()).into_response()
    }
}
