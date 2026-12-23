use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum SentryError {
    #[error("couldn't reach Sentry ({reason})")]
    #[failure(name = "SentryRequestError")]
    Unreachable { reason: &'static str },
    #[error("Sentry answered {status}: {detail}")]
    #[failure(name = "SentryRequestError")]
    Answered { status: u16, detail: String },
    #[error("this bot can't see a Sentry issue '{issue}'; search for issues to find one")]
    #[failure(name = "SentryIssueUnavailableError")]
    IssueUnavailable { issue: String },
    #[error("this bot can't see Sentry project '{project}'; call list_sentry_projects")]
    #[failure(name = "SentryProjectNotAllowedError")]
    ProjectNotAllowed { project: String },
    #[error("Invalid Sentry webhook")]
    #[failure(status = BAD_REQUEST, name = "InvalidWebhookError")]
    InvalidWebhook,
}

impl SentryError {
    pub fn unanswered(error: &reqwest::Error) -> Self {
        let reason = match error {
            error if error.is_timeout() => "it took too long to answer",
            error if error.is_connect() => "the connection failed",
            _ => "the connection was lost",
        };
        Self::Unreachable { reason }
    }

    pub fn is_missing(&self) -> bool {
        matches!(self, Self::Answered { status: 404, .. })
    }
}
