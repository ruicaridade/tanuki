use reqwest::StatusCode;
use tanuki_plugin::protocol::PluginFailure;
use tanuki_plugin::{Refusal, WriteOutcome};
use uuid::Uuid;

pub type Result<T = (), E = TelegramError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum TelegramError {
    #[error("this update doesn't come from Telegram")]
    Unverified,
    #[error("this request carries no credentials Tanuki recognises")]
    Unauthenticated,
    #[error("the request body is larger than {limit} bytes")]
    TooLarge { limit: usize },
    #[error("{0}")]
    Malformed(String),
    #[error("Not Found")]
    RouteMissing,
    #[error("the bot has no working Telegram connection")]
    Disconnected,
    #[error("the turn didn't start from a Telegram message")]
    Event,
    #[error("the event {0} that started this turn can't be replied to")]
    ReplyOrigin(Uuid),
    #[error("there is no such Telegram account")]
    AccountMissing,
    #[error("another bot already uses this token; create one bot in @BotFather for each")]
    TokenTaken,
    #[error("Telegram can only reach Tanuki when TANUKI_PUBLIC_URL is an https address")]
    Address,
    #[error("Telegram may have received the request: {reason}")]
    Uncertain { reason: String },
    #[error("Telegram is unavailable: {reason}")]
    Unavailable { reason: String },
    #[error("Telegram refused the request: {reason}")]
    Refused { reason: String },
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Link(#[from] url::ParseError),
    #[error(transparent)]
    Tanuki(#[from] Refusal),
}

impl TelegramError {
    pub fn write(outcome: WriteOutcome, reason: impl Into<String>) -> Self {
        let reason = reason.into();

        match outcome {
            WriteOutcome::Uncertain => Self::Uncertain { reason },
            WriteOutcome::Unavailable => Self::Unavailable { reason },
            WriteOutcome::Refused => Self::Refused { reason },
        }
    }

    pub fn before_writing(self) -> Self {
        let Refusal(failure) = self.into();
        Self::Tanuki(Refusal(PluginFailure { unwritten: true, ..failure }))
    }

    pub fn status(&self) -> Option<StatusCode> {
        match self {
            Self::Unverified | Self::Unauthenticated => Some(StatusCode::UNAUTHORIZED),
            Self::TooLarge { .. } => Some(StatusCode::PAYLOAD_TOO_LARGE),
            Self::Malformed(_) => Some(StatusCode::UNPROCESSABLE_ENTITY),
            Self::Disconnected => Some(StatusCode::CONFLICT),
            Self::RouteMissing | Self::AccountMissing => Some(StatusCode::NOT_FOUND),
            Self::Event
            | Self::ReplyOrigin(_)
            | Self::TokenTaken
            | Self::Address
            | Self::Uncertain { .. }
            | Self::Unavailable { .. }
            | Self::Refused { .. }
            | Self::Database(_)
            | Self::Json(_)
            | Self::Link(_)
            | Self::Tanuki(_) => None,
        }
    }
}

impl From<TelegramError> for Refusal {
    fn from(error: TelegramError) -> Self {
        let (permanent, unwritten) = match error {
            TelegramError::Tanuki(refusal) => return refusal,
            TelegramError::Disconnected | TelegramError::Refused { .. } => (true, true),
            TelegramError::Event
            | TelegramError::TokenTaken
            | TelegramError::Address
            | TelegramError::Uncertain { .. } => (true, false),
            TelegramError::Unavailable { .. } => (false, true),
            TelegramError::Unverified
            | TelegramError::Unauthenticated
            | TelegramError::TooLarge { .. }
            | TelegramError::Malformed(_)
            | TelegramError::ReplyOrigin(_)
            | TelegramError::RouteMissing
            | TelegramError::AccountMissing
            | TelegramError::Database(_)
            | TelegramError::Json(_)
            | TelegramError::Link(_) => (false, false),
        };
        Self(PluginFailure { message: error.to_string(), permanent, unwritten })
    }
}
