use std::error::Error;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use slack_morphism::errors::SlackClientError;
use tanuki_plugin::Refusal;
use tanuki_plugin::protocol::PluginFailure;
use uuid::Uuid;

pub type Result<T = (), E = Failure> = std::result::Result<T, E>;

const UNCERTAIN: [&str; 3] = ["fatal_error", "internal_error", "service_unavailable"];
const PASSING: [&str; 4] = ["ratelimited", "rate_limited", "request_timeout", "team_added_to_org"];

#[derive(Debug, thiserror::Error)]
pub enum SlackError {
    #[error("Slack isn't configured: set TANUKI_PUBLIC_URL and TANUKI_SECRET_KEY")]
    NotConfigured,
    #[error("no Slack workspace '{team_id}' has been granted")]
    WorkspaceNotFound { team_id: String },
    #[error("Slack workspace '{team_id}' is being removed")]
    WorkspaceRemoving { team_id: String },
    #[error("remove Slack workspace '{team_id}' first; Tanuki can only forget it if Slack keeps its apps")]
    WorkspaceInUse { team_id: String },
    #[error("no Slack app '{app_id}' in workspace '{team_id}' is waiting to be deleted")]
    AppNotFound { team_id: String, app_id: String },
    #[error("Slack refused the configuration token: {reason}")]
    Grant { reason: String },
    #[error("{reason}")]
    Install { reason: String },
    #[error("the request isn't a Slack event Tanuki understands")]
    Event,
    #[error("the request's Slack signature is missing or invalid")]
    Signature,
    #[error("no Slack workspace has been granted to Tanuki yet")]
    NoWorkspace,
    #[error("Tanuki has {workspaces} Slack workspaces; say which one by its team id")]
    TeamRequired { workspaces: usize },
    #[error("the request body is larger than {limit} bytes")]
    TooLarge { limit: usize },
    #[error("no bot is named '{name}', or the person asking has no access to it")]
    BotNotFound { name: String },
    #[error("{email} has use access to bot '{bot}', and edit is needed: ask one of its owners for access")]
    BotNotEditable { email: String, bot: String },
    #[error("the event {event_id} that started this turn can't be replied to")]
    ReplyOrigin { event_id: Uuid },
    #[error("the bot has no installed Slack app in workspace {team_id}")]
    AppMissing { team_id: String },
    #[error("{reason}")]
    Target { reason: &'static str },
}

impl SlackError {
    pub fn install(reason: impl Into<String>) -> Self {
        Self::Install { reason: reason.into() }
    }

    fn status(&self) -> Option<StatusCode> {
        match self {
            Self::NotConfigured => Some(StatusCode::SERVICE_UNAVAILABLE),
            Self::WorkspaceNotFound { .. } | Self::AppNotFound { .. } | Self::BotNotFound { .. } => {
                Some(StatusCode::NOT_FOUND)
            }
            Self::WorkspaceRemoving { .. } | Self::WorkspaceInUse { .. } => Some(StatusCode::CONFLICT),
            Self::Grant { .. } | Self::Install { .. } | Self::Event => Some(StatusCode::BAD_REQUEST),
            Self::Signature => Some(StatusCode::UNAUTHORIZED),
            Self::NoWorkspace | Self::TeamRequired { .. } => Some(StatusCode::UNPROCESSABLE_ENTITY),
            Self::TooLarge { .. } => Some(StatusCode::PAYLOAD_TOO_LARGE),
            Self::BotNotEditable { .. } => Some(StatusCode::FORBIDDEN),
            Self::ReplyOrigin { .. } | Self::AppMissing { .. } | Self::Target { .. } => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SlackApiError {
    #[error("{reason}")]
    Uncertain { reason: String },
    #[error("{reason}")]
    Unavailable { reason: String },
    #[error("{reason}")]
    Refused { reason: String },
}

impl SlackApiError {
    pub fn is_passing(&self) -> bool {
        !matches!(self, Self::Refused { .. })
    }

    pub fn refused(reason: impl Into<String>) -> Self {
        Self::Refused { reason: reason.into() }
    }

    pub fn before_posting(self) -> Self {
        match self {
            Self::Uncertain { reason } => Self::Unavailable { reason },
            known => known,
        }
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

#[derive(Debug, PartialEq, Serialize)]
pub struct Problem {
    loc: Vec<String>,
    msg: String,
    #[serde(rename = "type")]
    kind: &'static str,
}

impl Problem {
    pub fn new(path: &str, msg: String) -> Self {
        let loc = path.split(['.', '[', ']']).filter(|part| !part.is_empty()).map(str::to_owned).collect();
        Self { loc, msg, kind: "invalid" }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error(transparent)]
    Slack(#[from] SlackError),
    #[error(transparent)]
    Api(#[from] SlackApiError),
    #[error(transparent)]
    Core(#[from] Refusal),
    #[error("Slack's tables can't be used: {0}")]
    Database(#[from] sqlx::Error),
    #[error("{0}")]
    Malformed(String),
    #[error("{}", .0.msg)]
    Invalid(Problem),
}

impl Failure {
    pub fn unwritten(self) -> Self {
        match self {
            Self::Core(Refusal(failure)) => Self::Core(Refusal(PluginFailure { unwritten: true, ..failure })),
            failure @ Self::Database(_) => Self::Core(Refusal::unwritten(failure)),
            failure => failure,
        }
    }

    pub fn status(&self) -> Option<StatusCode> {
        match self {
            Self::Slack(error) => error.status(),
            Self::Malformed(_) | Self::Invalid(_) => Some(StatusCode::UNPROCESSABLE_ENTITY),
            Self::Api(_) | Self::Core(_) | Self::Database(_) => None,
        }
    }
}

impl From<serde_json::Error> for Failure {
    fn from(error: serde_json::Error) -> Self {
        Self::Core(Refusal::new(error))
    }
}

impl From<url::ParseError> for Failure {
    fn from(error: url::ParseError) -> Self {
        Self::Core(Refusal::new(error))
    }
}

impl From<SlackError> for Refusal {
    fn from(error: SlackError) -> Self {
        Failure::Slack(error).into()
    }
}

impl From<Failure> for Refusal {
    fn from(failure: Failure) -> Self {
        let message = failure.to_string();

        match failure {
            Failure::Core(refusal) => refusal,
            Failure::Slack(SlackError::AppMissing { .. }) | Failure::Api(SlackApiError::Refused { .. }) => {
                Self::refused(message)
            }
            Failure::Api(SlackApiError::Unavailable { .. }) => Self::unwritten(message),
            Failure::Slack(_)
            | Failure::Api(SlackApiError::Uncertain { .. })
            | Failure::Database(_)
            | Failure::Malformed(_)
            | Failure::Invalid(_) => Self::new(message),
        }
    }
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
