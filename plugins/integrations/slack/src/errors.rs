use std::error::Error;

use axum::http::StatusCode;
use serde::Deserialize;
use slack_morphism::errors::SlackClientError;
use tanuki::prelude::*;

const UNCERTAIN: [&str; 3] = ["fatal_error", "internal_error", "service_unavailable"];
const PASSING: [&str; 4] = ["ratelimited", "rate_limited", "request_timeout", "team_added_to_org"];

#[derive(Debug, thiserror::Error, Failure)]
pub enum SlackError {
    #[error("Slack isn't configured: set TANUKI_PUBLIC_URL and TANUKI_SECRET_KEY")]
    #[failure(status = SERVICE_UNAVAILABLE, name = "SlackNotConfiguredError")]
    NotConfigured,
    #[error("no Slack workspace '{team_id}' has been granted")]
    #[failure(status = NOT_FOUND, name = "SlackWorkspaceNotFoundError")]
    WorkspaceNotFound { team_id: String },
    #[error("Slack workspace '{team_id}' is being removed")]
    #[failure(status = CONFLICT, name = "SlackWorkspaceRemovingError")]
    WorkspaceRemoving { team_id: String },
    #[error("remove Slack workspace '{team_id}' first; Tanuki can only forget it if Slack keeps its apps")]
    #[failure(status = CONFLICT, name = "SlackWorkspaceInUseError")]
    WorkspaceInUse { team_id: String },
    #[error("no Slack app '{app_id}' in workspace '{team_id}' is waiting to be deleted")]
    #[failure(status = NOT_FOUND, name = "SlackAppNotFoundError")]
    AppNotFound { team_id: String, app_id: String },
    #[error("Slack refused the configuration token: {reason}")]
    #[failure(status = BAD_REQUEST, name = "SlackGrantError")]
    Grant { reason: String },
    #[error("{reason}")]
    #[failure(status = BAD_REQUEST, name = "SlackInstallError")]
    Install { reason: String },
    #[error("the request isn't a Slack event Tanuki understands")]
    #[failure(status = BAD_REQUEST, name = "SlackEventError")]
    Event,
    #[error("the request's Slack signature is missing or invalid")]
    #[failure(status = UNAUTHORIZED, name = "SlackSignatureError")]
    Signature,
    #[error("no Slack workspace has been granted to Tanuki yet")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "SlackTeamRequiredError")]
    NoWorkspace,
    #[error("Tanuki has {workspaces} Slack workspaces; say which one by its team id")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "SlackTeamRequiredError")]
    TeamRequired { workspaces: usize },
    #[error("the bot has no installed Slack app in workspace {team_id}")]
    #[failure(unwritten, permanent, name = "SlackAppMissingError")]
    AppMissing { team_id: String },
    #[error("{reason}")]
    #[failure(name = "SlackTargetError")]
    Target { reason: &'static str },
    #[error("{reason}")]
    #[failure(name = "SlackFileError")]
    File { reason: String },
}

impl SlackError {
    pub fn install(reason: impl Into<String>) -> Self {
        Self::Install { reason: reason.into() }
    }
}

#[derive(Debug, thiserror::Error, Failure)]
pub enum SlackApiError {
    #[error("{reason}")]
    #[failure(name = "SlackApiCallError")]
    Uncertain { reason: String },
    #[error("{reason}")]
    #[failure(unwritten, name = "SlackUnavailableError")]
    Unavailable { reason: String },
    #[error("{reason}")]
    #[failure(unwritten, permanent, name = "SlackRefusedError")]
    Refused { reason: String },
    #[error("{reason}")]
    #[failure(name = "SlackUploadUnconfirmedError")]
    Unconfirmed { reason: String },
}

impl SlackApiError {
    pub fn refused(reason: impl Into<String>) -> Self {
        Self::Refused { reason: reason.into() }
    }

    pub fn in_upload(error: SlackClientError) -> Self {
        if answered(&error) {
            return Self::Uncertain { reason: Self::from(error).to_string() };
        }

        let reason = format!("the connection to Slack failed during the upload ({})", Self::from(error));
        Self::Unconfirmed { reason }
    }

    fn answer(status: StatusCode, body: Option<&str>) -> Self {
        let Some(detail) = body.and_then(|body| serde_json::from_str::<ErrorDetail>(body).ok()) else {
            let reason = "Slack returned an error".to_owned();
            return match status {
                StatusCode::TOO_MANY_REQUESTS => Self::Unavailable { reason },
                _ => Self::Uncertain { reason },
            };
        };

        let reason = detail.describe();
        let code = detail.error.as_str();

        if status == StatusCode::TOO_MANY_REQUESTS {
            Self::Unavailable { reason }
        } else if status.is_server_error() || UNCERTAIN.contains(&code) {
            Self::Uncertain { reason }
        } else if PASSING.contains(&code) {
            Self::Unavailable { reason }
        } else {
            Self::Refused { reason }
        }
    }
}

impl From<SlackClientError> for SlackApiError {
    fn from(error: SlackClientError) -> Self {
        match &error {
            SlackClientError::ApiError(answer) => {
                Self::answer(StatusCode::OK, answer.http_response_body.as_deref())
            }
            SlackClientError::HttpError(answer) => {
                Self::answer(answer.status_code, answer.http_response_body.as_deref())
            }
            SlackClientError::RateLimitError(answer) => {
                Self::answer(StatusCode::TOO_MANY_REQUESTS, answer.http_response_body.as_deref())
            }
            SlackClientError::ProtocolError(answer) => Self::Uncertain {
                reason: format!("Slack returned an unexpected response: {}", answer.json_error),
            },
            unanswered if never_connected(unanswered) => Self::Unavailable { reason: describe(unanswered) },
            unanswered => Self::Uncertain { reason: describe(unanswered) },
        }
    }
}

pub fn answered(error: &SlackClientError) -> bool {
    matches!(
        error,
        SlackClientError::ApiError(_)
            | SlackClientError::HttpError(_)
            | SlackClientError::RateLimitError(_)
            | SlackClientError::ProtocolError(_)
    )
}

fn never_connected(error: &SlackClientError) -> bool {
    cause(error)
        .and_then(|cause| cause.downcast_ref::<hyper_util::client::legacy::Error>())
        .is_some_and(|failure| failure.is_connect())
}

fn cause(error: &SlackClientError) -> Option<&(dyn Error + 'static)> {
    let cause = match error {
        SlackClientError::HttpProtocolError(failure) => failure.cause.as_deref(),
        SlackClientError::SystemError(failure) => failure.cause.as_deref(),
        _ => None,
    };
    cause.map(|cause| cause as &(dyn Error + 'static))
}

fn describe(error: &SlackClientError) -> String {
    let causes: Vec<_> =
        std::iter::successors(cause(error), |&cause| cause.source()).map(ToString::to_string).collect();

    if causes.is_empty() { error.to_string() } else { causes.join(": ") }
}

#[derive(Deserialize)]
struct ErrorDetail {
    error: String,
    #[serde(default)]
    errors: Vec<ErrorItem>,
}

#[derive(Deserialize)]
struct ErrorItem {
    message: String,
    pointer: Option<String>,
}

impl ErrorDetail {
    fn describe(&self) -> String {
        let details: Vec<_> = self
            .errors
            .iter()
            .map(|item| match &item.pointer {
                Some(pointer) => format!("{} ({pointer})", item.message),
                None => item.message.clone(),
            })
            .collect();

        if details.is_empty() {
            self.error.clone()
        } else {
            format!("{}: {}", self.error, details.join("; "))
        }
    }
}
