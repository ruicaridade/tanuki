use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use tanuki_protocol::{ADAPTER_VERSION, AdapterProblem, AdapterRefusal};
use thiserror::Error;
use tracing::warn;

pub type Result<T = (), E = AdapterError> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("the token isn't valid")]
    Unauthorized,
    #[error("this adapter speaks version {ADAPTER_VERSION} and doesn't know this request")]
    WrongVersion,
    #[error("the request isn't valid: {0}")]
    Invalid(String),
    #[error("this computer isn't running")]
    NotRunning,
    #[error("{0}")]
    NotOffered(String),
    #[error("{0}")]
    TooMany(String),
    #[error("{0}")]
    Failed(String),
}

impl AdapterError {
    const fn problem(&self) -> AdapterProblem {
        match self {
            Self::Unauthorized => AdapterProblem::Unauthorized,
            Self::WrongVersion => AdapterProblem::WrongVersion,
            Self::Invalid(_) => AdapterProblem::Invalid,
            Self::NotRunning => AdapterProblem::NotRunning,
            Self::NotOffered(_) => AdapterProblem::NotOffered,
            Self::TooMany(_) => AdapterProblem::TooMany,
            Self::Failed(_) => AdapterProblem::Failed,
        }
    }

    const fn status(&self) -> StatusCode {
        match self {
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::WrongVersion => StatusCode::NOT_FOUND,
            Self::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::NotRunning | Self::NotOffered(_) => StatusCode::CONFLICT,
            Self::TooMany(_) => StatusCode::TOO_MANY_REQUESTS,
            Self::Failed(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for AdapterError {
    fn into_response(self) -> Response {
        if matches!(self, Self::Failed(_)) {
            warn!(error = %self, "a request failed");
        }

        let refusal = AdapterRefusal { problem: self.problem(), reason: self.to_string() };
        (self.status(), Json(refusal)).into_response()
    }
}
