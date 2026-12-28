use reqwest::StatusCode;
use tanuki_plugin::{Refusal, WriteOutcome};
use uuid::Uuid;

use crate::schema::Problem;

pub type Result<T = (), E = ImessageError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum MessageError {
    #[error("this event doesn't come from Photon")]
    Unverified,
    #[error("the bot has no working iMessage connection")]
    Disconnected,
    #[error("the turn didn't start from an iMessage")]
    Event,
    #[error("the event {0} that started this turn can't be replied to")]
    Origin(Uuid),
    #[error("there is no such iMessage account")]
    AccountMissing,
    #[error("another bot already uses this Photon project; create one project for each")]
    ProjectTaken,
    #[error("Photon can only reach Tanuki when TANUKI_PUBLIC_URL is an https address")]
    Address,
}

#[derive(Debug, thiserror::Error)]
pub enum PhotonError {
    #[error("Photon may have received the request: {0}")]
    Uncertain(String),
    #[error("Photon is unavailable: {0}")]
    Unavailable(String),
    #[error("Photon refused the request: {0}")]
    Refused(String),
}

impl PhotonError {
    pub fn new(outcome: WriteOutcome, reason: impl Into<String>) -> Self {
        let reason = reason.into();

        match outcome {
            WriteOutcome::Uncertain => Self::Uncertain(reason),
            WriteOutcome::Unavailable => Self::Unavailable(reason),
            WriteOutcome::Refused => Self::Refused(reason),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    #[error("this request carries no credentials Tanuki recognises")]
    Unauthenticated,
    #[error("Not Found")]
    Unknown,
    #[error("the request body is larger than {limit} bytes")]
    TooLarge { limit: usize },
    #[error("the body isn't valid JSON: {0}")]
    Malformed(serde_json::Error),
    #[error("{}", .0.msg)]
    Invalid(Problem),
}

impl RequestError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::Unauthenticated => StatusCode::UNAUTHORIZED,
            Self::Unknown => StatusCode::NOT_FOUND,
            Self::TooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Malformed(_) | Self::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImessageError {
    #[error(transparent)]
    Message(#[from] MessageError),
    #[error(transparent)]
    Photon(#[from] PhotonError),
    #[error(transparent)]
    Request(#[from] RequestError),
    #[error(transparent)]
    Core(#[from] Refusal),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl ImessageError {
    pub fn cannot_work(&self) -> bool {
        matches!(self, Self::Message(_) | Self::Photon(PhotonError::Refused(_)))
    }

    pub fn status(&self) -> Option<StatusCode> {
        match self {
            Self::Message(MessageError::Unverified) => Some(StatusCode::UNAUTHORIZED),
            Self::Message(MessageError::Disconnected) => Some(StatusCode::CONFLICT),
            Self::Message(MessageError::AccountMissing) => Some(StatusCode::NOT_FOUND),
            Self::Request(error) => Some(error.status()),
            _ => None,
        }
    }
}

impl From<MessageError> for Refusal {
    fn from(error: MessageError) -> Self {
        match error {
            MessageError::Disconnected => Self::refused(error),
            MessageError::Event | MessageError::ProjectTaken | MessageError::Address => {
                Self::permanent(error)
            }
            MessageError::Unverified | MessageError::Origin(_) | MessageError::AccountMissing => {
                Self::new(error)
            }
        }
    }
}

impl From<PhotonError> for Refusal {
    fn from(error: PhotonError) -> Self {
        match error {
            PhotonError::Uncertain(_) => Self::permanent(error),
            PhotonError::Unavailable(_) => Self::unwritten(error),
            PhotonError::Refused(_) => Self::refused(error),
        }
    }
}

impl From<ImessageError> for Refusal {
    fn from(error: ImessageError) -> Self {
        match error {
            ImessageError::Message(error) => error.into(),
            ImessageError::Photon(error) => error.into(),
            ImessageError::Core(refusal) => refusal,
            ImessageError::Request(_) | ImessageError::Database(_) | ImessageError::Json(_) => {
                Self::new(error)
            }
        }
    }
}
