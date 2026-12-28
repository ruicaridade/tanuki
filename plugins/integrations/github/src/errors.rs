use std::error::Error as StandardError;

use axum::http::StatusCode;
use octocrab::Error as ClientError;
use tanuki_plugin::protocol::PluginFailure;
use tanuki_plugin::{Refusal, WriteOutcome};
use tracing::error;

const REASON: usize = 500;

#[derive(Debug, thiserror::Error)]
pub enum GithubError {
    #[error("GitHub refused to {action} ({status}): {reason}")]
    Api { action: &'static str, status: u16, reason: String },
    #[error("GitHub refused to {action} ({status}): {reason}")]
    Unavailable { action: &'static str, status: u16, reason: String },
    #[error("GitHub refused to {action} ({status}): {reason}")]
    Refused { action: &'static str, status: u16, reason: String },
    #[error("the GitHub App's private key can't sign requests; an admin needs to replace it")]
    Credential,
    #[error("the GitHub App isn't installed on '{owner}'; install it there first")]
    NotInstalled { owner: String },
    #[error("GitHub's answer doesn't say what it created")]
    Unreceipted,
    #[error("Upstream tool unavailable")]
    Unreached,
    #[error("GitHub may have done this, but its answer was lost")]
    Lost,
    #[error("Arguments denied by tool policy: {tool}")]
    Denied { tool: String },
    #[error("This GitHub App belongs to a different bot.")]
    OtherBot,
    #[error("The bot connection changed before delivery.")]
    Changed,
}

impl GithubError {
    pub fn failed(action: &'static str, error: ClientError) -> Self {
        match (&error, unanswered(&error)) {
            (ClientError::GitHub { source, .. }, _) => {
                let status = source.status_code;
                let reason = source.message.chars().take(REASON).collect();
                Self::new(WriteOutcome::answered(status), action, status.as_u16(), reason)
            }
            (_, Some(sent)) => {
                Self::new(WriteOutcome::unanswered(sent), action, 0, describe(sent).to_owned())
            }
            _ => Self::Api { action, status: 200, reason: error.to_string() },
        }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Api { status, .. } | Self::Unavailable { status, .. } | Self::Refused { status, .. } => {
                Some(*status)
            }
            _ => None,
        }
    }

    fn new(outcome: WriteOutcome, action: &'static str, status: u16, reason: String) -> Self {
        match outcome {
            WriteOutcome::Uncertain => Self::Api { action, status, reason },
            WriteOutcome::Unavailable => Self::Unavailable { action, status, reason },
            WriteOutcome::Refused => Self::Refused { action, status, reason },
        }
    }
}

impl From<GithubError> for Refusal {
    fn from(error: GithubError) -> Self {
        let (permanent, unwritten) = match &error {
            GithubError::Api { .. } => (false, false),
            GithubError::Unavailable { .. } | GithubError::Unreached => (false, true),
            GithubError::Unreceipted | GithubError::Lost => (true, false),
            GithubError::Refused { .. }
            | GithubError::Credential
            | GithubError::NotInstalled { .. }
            | GithubError::Denied { .. }
            | GithubError::OtherBot
            | GithubError::Changed => (true, true),
        };
        Self(PluginFailure { message: error.to_string(), permanent, unwritten })
    }
}

fn unanswered<'a>(error: &'a (dyn StandardError + 'static)) -> Option<&'a reqwest::Error> {
    error.downcast_ref().or_else(|| unanswered(error.source()?))
}

fn describe(error: &reqwest::Error) -> &'static str {
    match error {
        error if error.is_timeout() => "GitHub took too long to answer",
        error if error.is_connect() => "couldn't connect to GitHub",
        _ => "the connection to GitHub failed",
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("GitHub App setup needs TANUKI_PUBLIC_URL and TANUKI_SECRET_KEY")]
    Unavailable,
    #[error("pass owner, or set TANUKI_GITHUB_OWNER, to name the organization or user for the app")]
    OwnerMissing,
    #[error("GitHub App setup failed: {reason}")]
    Failed { reason: String },
    #[error(
        "bot '{bot}' was connected to GitHub while this setup ran, so the new App wasn't kept; \
        delete it on GitHub, settle which connection the bot keeps, and start again"
    )]
    Conflict { bot: String },
    #[error("GitHub couldn't finish creating the App; wait a moment and start the setup again")]
    Upstream,
    #[error("Tanuki couldn't reach GitHub to create the App; wait a moment and start the setup again")]
    Unreachable,
    #[error("only a Tanuki admin can do this")]
    AdminRequired,
    #[error("no bot is named '{name}', or the person asking has no access to it")]
    BotMissing { name: String },
    #[error("{reason}")]
    Malformed { reason: String },
    #[error(transparent)]
    Internal(#[from] Refusal),
}

impl From<SetupError> for Refusal {
    fn from(error: SetupError) -> Self {
        match error {
            SetupError::Internal(refusal) => refusal,
            error => Self::refused(error),
        }
    }
}

impl SetupError {
    pub fn failed(reason: impl Into<String>) -> Self {
        Self::Failed { reason: reason.into() }
    }

    pub fn stored(error: sqlx::Error) -> Self {
        error!(?error, "the setup can't be stored");
        Self::Internal(Refusal::new("the setup can't be stored right now"))
    }

    pub fn status(&self) -> Option<StatusCode> {
        Some(match self {
            Self::Unavailable | Self::Unreachable => StatusCode::SERVICE_UNAVAILABLE,
            Self::OwnerMissing | Self::Failed { .. } => StatusCode::BAD_REQUEST,
            Self::Conflict { .. } => StatusCode::CONFLICT,
            Self::Upstream => StatusCode::BAD_GATEWAY,
            Self::AdminRequired => StatusCode::FORBIDDEN,
            Self::BotMissing { .. } => StatusCode::NOT_FOUND,
            Self::Malformed { .. } => StatusCode::UNPROCESSABLE_ENTITY,
            Self::Internal(_) => return None,
        })
    }
}
