use std::fmt::Display;

use reqwest::StatusCode;
use tanuki_plugin::protocol::PluginFailure;
use tanuki_plugin::{Refusal, WriteOutcome};

pub type Result<T = (), E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Google(#[from] GoogleError),
    #[error(transparent)]
    Drive(#[from] DriveError),
    #[error(transparent)]
    Format(#[from] FormatError),
    #[error(transparent)]
    Watch(#[from] WatchError),
    #[error(transparent)]
    Request(#[from] RequestError),
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error("the plugin's database didn't answer")]
    Database(#[from] sqlx::Error),
}

impl Error {
    pub fn status_code(&self) -> Option<StatusCode> {
        match self {
            Self::Google(error) => error.status_code(),
            Self::Drive(_)
            | Self::Format(_)
            | Self::Watch(_)
            | Self::Request(_)
            | Self::Refused(_)
            | Self::Database(_) => None,
        }
    }

    pub fn is_survivable(&self) -> bool {
        match self {
            Self::Google(error) => error.is_request(),
            Self::Watch(_) => true,
            Self::Drive(_) | Self::Format(_) | Self::Request(_) | Self::Refused(_) | Self::Database(_) => {
                false
            }
        }
    }

    pub fn is_unreadable(&self) -> bool {
        match self {
            Self::Google(error) => error.is_request(),
            Self::Drive(_) => true,
            Self::Format(_) | Self::Watch(_) | Self::Request(_) | Self::Refused(_) | Self::Database(_) => {
                false
            }
        }
    }
}

impl From<Error> for Refusal {
    fn from(error: Error) -> Self {
        let message = error.to_string();

        match error {
            Error::Google(GoogleError::Unavailable { .. } | GoogleError::Token { .. }) => {
                Self::unwritten(message)
            }
            Error::Google(GoogleError::Refused { .. } | GoogleError::Credential) | Error::Drive(_) => {
                Self::refused(message)
            }
            Error::Refused(refusal) => refusal,
            Error::Google(GoogleError::Request { .. })
            | Error::Format(_)
            | Error::Watch(_)
            | Error::Request(_)
            | Error::Database(_) => Self(PluginFailure { message, ..PluginFailure::default() }),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GoogleError {
    #[error("{}", describe(*status, detail))]
    Request { status: Option<StatusCode>, detail: String },
    #[error("{}", describe(*status, detail))]
    Unavailable { status: Option<StatusCode>, detail: String },
    #[error("{}", describe(*status, detail))]
    Refused { status: Option<StatusCode>, detail: String },
    #[error("the service account's private key can't sign requests; an admin needs to replace it")]
    Credential,
    #[error(
        "Google wouldn't issue the service account a token ({reason}); an admin may need to grant its \
        client id the connection's scope in domain-wide delegation"
    )]
    Token { reason: String },
}

fn describe(status: Option<StatusCode>, detail: &str) -> String {
    match status {
        Some(status) => format!("Google Drive answered {}: {detail}", status.as_u16()),
        None => detail.to_owned(),
    }
}

impl GoogleError {
    pub fn request(detail: impl Into<String>) -> Self {
        Self::Request { status: None, detail: detail.into() }
    }

    pub fn unexpected(status: StatusCode, reason: impl Display) -> Self {
        let detail = format!("Google Drive sent an unexpected response: {reason}");
        Self::Request { status: Some(status), detail }
    }

    pub fn unanswered(error: reqwest::Error) -> Self {
        let outcome = WriteOutcome::unanswered(&error);
        Self::new(outcome, None, format!("couldn't reach Google Drive ({})", error.without_url()))
    }

    pub fn answered(status: StatusCode, detail: String) -> Self {
        Self::new(WriteOutcome::answered(status), Some(status), detail)
    }

    fn new(outcome: WriteOutcome, status: Option<StatusCode>, detail: String) -> Self {
        match outcome {
            WriteOutcome::Uncertain => Self::Request { status, detail },
            WriteOutcome::Unavailable => Self::Unavailable { status, detail },
            WriteOutcome::Refused => Self::Refused { status, detail },
        }
    }

    pub fn before_writing(self) -> Self {
        match self {
            Self::Request { status, detail } => Self::Unavailable { status, detail },
            known => known,
        }
    }

    pub fn status_code(&self) -> Option<StatusCode> {
        match self {
            Self::Request { status, .. }
            | Self::Unavailable { status, .. }
            | Self::Refused { status, .. } => *status,
            Self::Credential | Self::Token { .. } => None,
        }
    }

    pub fn is_request(&self) -> bool {
        !matches!(self, Self::Credential | Self::Token { .. })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DriveError {
    #[error("this bot can't see a Google Drive file '{file}'; search Google Drive to find one")]
    FileUnavailable { file: String },
    #[error("this bot can't use shared drive '{drive}'; call list_google_shared_drives")]
    DriveNotAllowed { drive: String },
    #[error("'{name}' isn't a folder")]
    NotFolder { name: String },
    #[error("folder '{name}' isn't in shared drive '{drive}'; search with only one of them")]
    FolderOutsideDrive { name: String, drive: String },
    #[error("'{name}' is a folder; search Google Drive with it as the folder to list it")]
    FolderRead { name: String },
    #[error(
        "'{name}' is {mime_type}, which can't be read as text; Google Docs, Sheets, Slides and text files can"
    )]
    Unreadable { name: String, mime_type: String },
    #[error("'{name}' is {size} bytes, over the {limit}-byte limit for reading files")]
    FileTooLarge { name: String, size: u64, limit: u64 },
    #[error("couldn't read '{name}': {reason}")]
    Parse { name: String, reason: FormatError },
    #[error("Google Drive can't convert {extension} files")]
    Conversion { extension: String },
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct FormatError(pub String);

impl FormatError {
    pub fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

macro_rules! unreadable {
    ($($kind:ty),* $(,)?) => {
        $(
            impl From<$kind> for FormatError {
                fn from(error: $kind) -> Self {
                    Self(error.to_string())
                }
            }
        )*
    };
}

unreadable!(
    std::io::Error,
    zip::result::ZipError,
    quick_xml::Error,
    quick_xml::events::attributes::AttrError,
    roxmltree::Error,
    pdf_oxide::Error,
    csv::Error,
);

#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    #[error("this request carries no credentials Tanuki recognises")]
    Unauthenticated,
    #[error("the request body is larger than {limit} bytes")]
    TooLarge { limit: usize },
    #[error("invalid Google Workspace notification")]
    Notification,
    #[error("Internal Server Error")]
    KeysUnavailable,
    #[error("{bot} isn't connected to google_drive")]
    NotConnected { bot: String },
    #[error("Could not verify access. Check the credentials, permissions and provider settings.")]
    Check,
    #[error("{0}")]
    Malformed(#[from] Refusal),
}

impl RequestError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::Unauthenticated => StatusCode::UNAUTHORIZED,
            Self::TooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Notification => StatusCode::BAD_REQUEST,
            Self::KeysUnavailable => StatusCode::INTERNAL_SERVER_ERROR,
            Self::NotConnected { .. } => StatusCode::NOT_FOUND,
            Self::Check | Self::Malformed(_) => StatusCode::UNPROCESSABLE_ENTITY,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum WatchError {
    #[error("Drive returned an incomplete folder listing")]
    IncompleteListing,
    #[error("Drive repeated a folder page")]
    RepeatedPage,
    #[error("Drive watch has incompatible descendant settings")]
    Descendants,
    #[error("each connection needs its own Pub/Sub topic and push subscription")]
    SharedTopic,
    #[error("{count} Drive watches failed to sync. {first}")]
    Sync { count: usize, first: Box<Error> },
}
