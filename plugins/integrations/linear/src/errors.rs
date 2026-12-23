use tanuki::failures::WriteOutcome;
use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum LinearError {
    #[error("Linear refused connection '{connection}''s app credentials: {reason}")]
    #[failure(unwritten, name = "LinearAuthError")]
    Unauthorized { connection: String, reason: String },
    #[error(
        "connection '{connection}' uses the same Linear OAuth app, and Linear revokes an app's tokens \
        when another connection asks for different access; give each connection its own app"
    )]
    #[failure(name = "LinearSharedAppError")]
    SharedApp { connection: String },
    #[error("Linear rejected the request: {reason}")]
    #[failure(name = "LinearApiError")]
    Api { reason: String },
    #[error("Linear rejected the request: {reason}")]
    #[failure(unwritten, name = "LinearUnavailableError")]
    Unavailable { reason: String },
    #[error("Linear rejected the request: {reason}")]
    #[failure(unwritten, permanent, name = "LinearRefusedError")]
    Refused { reason: String },
    #[error("Linear has no {kind} '{value}'")]
    #[failure(name = "LinearLookupError")]
    NotFound { kind: String, value: String },
    #[error("Linear has several labels named '{name}'; pick one of {}", choices.join(", "))]
    #[failure(name = "LinearAmbiguousLabelError")]
    AmbiguousLabel { name: String, choices: Vec<String> },
    #[error("no bot has that avatar")]
    #[failure(status = NOT_FOUND, name = "LinearAvatarNotFoundError")]
    AvatarNotFound,
}

impl LinearError {
    pub fn api(reason: impl Into<String>) -> Self {
        Self::Api { reason: reason.into() }
    }

    pub fn not_found(kind: impl Into<String>, value: impl Into<String>) -> Self {
        Self::NotFound { kind: kind.into(), value: value.into() }
    }

    pub fn write(outcome: WriteOutcome, reason: String) -> Self {
        match outcome {
            WriteOutcome::Uncertain => Self::Api { reason },
            WriteOutcome::Unavailable => Self::Unavailable { reason },
            WriteOutcome::Refused => Self::Refused { reason },
        }
    }

    pub fn unanswered(error: &reqwest::Error) -> Self {
        let reason = format!("couldn't reach Linear ({})", describe(error));
        Self::write(WriteOutcome::unanswered(error), reason)
    }
}

pub fn describe(error: &reqwest::Error) -> &'static str {
    match error {
        error if error.is_timeout() => "it took too long to answer",
        error if error.is_connect() => "the connection failed",
        _ => "the connection was lost",
    }
}
