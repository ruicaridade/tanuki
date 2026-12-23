use std::error::Error as StandardError;

use octocrab::Error as ClientError;
use tanuki::failures::WriteOutcome;
use tanuki::prelude::*;

const REASON: usize = 500;

#[derive(Debug, thiserror::Error, Failure)]
pub enum GithubError {
    #[error("GitHub refused to {action} ({status}): {reason}")]
    #[failure(name = "GithubApiError")]
    Api { action: &'static str, status: u16, reason: String },
    #[error("GitHub refused to {action} ({status}): {reason}")]
    #[failure(unwritten, name = "GithubUnavailableError")]
    Unavailable { action: &'static str, status: u16, reason: String },
    #[error("GitHub refused to {action} ({status}): {reason}")]
    #[failure(unwritten, permanent, name = "GithubRefusedError")]
    Refused { action: &'static str, status: u16, reason: String },
    #[error("the GitHub App's private key can't sign requests; an admin needs to replace it")]
    #[failure(unwritten, permanent, name = "GithubCredentialError")]
    Credential,
    #[error("the GitHub App isn't installed on '{owner}'; install it there first")]
    #[failure(unwritten, permanent, name = "GithubInstallationNotFoundError")]
    NotInstalled { owner: String },
    #[error("GitHub's answer doesn't say what it created")]
    #[failure(name = "GithubReceiptError")]
    Unreceipted,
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

#[derive(Debug, thiserror::Error, Failure)]
pub enum SetupError {
    #[error("GitHub App setup needs TANUKI_PUBLIC_URL and TANUKI_SECRET_KEY")]
    #[failure(status = SERVICE_UNAVAILABLE, name = "GithubSetupUnavailableError")]
    Unavailable,
    #[error("pass owner, or set TANUKI_GITHUB_OWNER, to name the organization or user for the app")]
    #[failure(status = BAD_REQUEST, name = "GithubOwnerMissingError")]
    OwnerMissing,
    #[error("GitHub App setup failed: {reason}")]
    #[failure(status = BAD_REQUEST, name = "GithubSetupError")]
    Failed { reason: String },
    #[error(
        "bot '{bot}' was connected to GitHub while this setup ran, so the new App wasn't kept; \
        delete it on GitHub, settle which connection the bot keeps, and start again"
    )]
    #[failure(status = CONFLICT, name = "GithubSetupConflictError")]
    Conflict { bot: String },
    #[error("GitHub couldn't finish creating the App; wait a moment and start the setup again")]
    #[failure(status = BAD_GATEWAY, name = "GithubUpstreamError")]
    Upstream,
    #[error("Tanuki couldn't reach GitHub to create the App; wait a moment and start the setup again")]
    #[failure(status = SERVICE_UNAVAILABLE, name = "GithubUnreachableError")]
    Unreachable,
}

impl SetupError {
    pub fn failed(reason: impl Into<String>) -> Self {
        Self::Failed { reason: reason.into() }
    }
}
