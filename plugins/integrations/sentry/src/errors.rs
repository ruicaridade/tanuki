use tanuki_plugin::Refusal;

#[derive(Debug, thiserror::Error)]
pub enum SentryError {
    #[error("couldn't reach Sentry ({reason})")]
    Unreachable { reason: &'static str },
    #[error("Sentry answered {status}: {detail}")]
    Answered { status: u16, detail: String },
    #[error("this bot can't see a Sentry issue '{issue}'; search for issues to find one")]
    IssueUnavailable { issue: String },
    #[error("this bot can't see Sentry project '{project}'; call list_sentry_projects")]
    ProjectNotAllowed { project: String },
    #[error("Arguments denied by tool policy: {tool}")]
    Denied { tool: String },
    #[error("this bot may only read Sentry")]
    ReadOnly,
}

#[derive(Debug, thiserror::Error)]
#[error("Invalid Sentry webhook")]
pub struct InvalidWebhook;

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

impl From<SentryError> for Refusal {
    fn from(error: SentryError) -> Self {
        match error {
            SentryError::IssueUnavailable { .. }
            | SentryError::ProjectNotAllowed { .. }
            | SentryError::Denied { .. }
            | SentryError::ReadOnly => Self::refused(error),
            SentryError::Unreachable { .. } | SentryError::Answered { .. } => Self::new(error),
        }
    }
}
