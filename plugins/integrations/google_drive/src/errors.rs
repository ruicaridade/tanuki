use std::fmt::Display;

use reqwest::StatusCode;
use tanuki::failures::WriteOutcome;
use tanuki::prelude::*;

use crate::NAME;

#[derive(Debug, thiserror::Error, Failure)]
pub enum GoogleError {
    #[error("{}", describe(*status, detail))]
    #[failure(name = "GoogleDriveRequestError")]
    Request { status: Option<StatusCode>, detail: String },
    #[error("{}", describe(*status, detail))]
    #[failure(unwritten, name = "GoogleDriveUnavailableError")]
    Unavailable { status: Option<StatusCode>, detail: String },
    #[error("{}", describe(*status, detail))]
    #[failure(unwritten, permanent, name = "GoogleDriveRefusedError")]
    Refused { status: Option<StatusCode>, detail: String },
    #[error("the service account's private key can't sign requests; an admin needs to replace it")]
    #[failure(unwritten, permanent, name = "GoogleDriveCredentialError")]
    Credential,
    #[error(
        "Google wouldn't issue the service account a token ({reason}); an admin may need to grant its \
        client id the connection's scope in domain-wide delegation"
    )]
    #[failure(unwritten, name = "GoogleDriveTokenError")]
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

#[derive(Debug, thiserror::Error, Failure)]
pub enum DriveError {
    #[error("this bot can't see a Google Drive file '{file}'; search Google Drive to find one")]
    #[failure(name = "GoogleDriveFileUnavailableError")]
    FileUnavailable { file: String },
    #[error("this bot can't use shared drive '{drive}'; call list_google_shared_drives")]
    #[failure(name = "GoogleDriveDriveNotAllowedError")]
    DriveNotAllowed { drive: String },
    #[error("'{name}' isn't a folder")]
    #[failure(name = "GoogleDriveNotFolderError")]
    NotFolder { name: String },
    #[error("folder '{name}' isn't in shared drive '{drive}'; search with only one of them")]
    #[failure(name = "GoogleDriveFolderOutsideDriveError")]
    FolderOutsideDrive { name: String, drive: String },
    #[error("'{name}' is a folder; search Google Drive with it as the folder to list it")]
    #[failure(name = "GoogleDriveFolderReadError")]
    FolderRead { name: String },
    #[error(
        "'{name}' is {mime_type}, which can't be read as text; Google Docs, Sheets, Slides and text files can"
    )]
    #[failure(name = "GoogleDriveUnreadableError")]
    Unreadable { name: String, mime_type: String },
    #[error("'{name}' is {size} bytes, over the {limit}-byte limit for reading files")]
    #[failure(name = "GoogleDriveFileTooLargeError")]
    FileTooLarge { name: String, size: u64, limit: u64 },
    #[error("couldn't read '{name}': {reason}")]
    #[failure(name = "GoogleDriveParseError")]
    Parse { name: String, reason: FormatError },
    #[error("Google Drive can't convert {extension} files")]
    #[failure(name = "GoogleDriveConversionError")]
    Conversion { extension: String },
}

#[derive(Debug, thiserror::Error, Failure)]
#[error("{0}")]
#[failure(name = "GoogleDriveFormatError")]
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

#[derive(Debug, thiserror::Error, Failure)]
#[error("invalid Google Workspace notification")]
#[failure(status = BAD_REQUEST, name = "GoogleDriveNotificationError")]
pub struct NotificationError;

#[derive(Debug, thiserror::Error, Failure)]
#[failure(name = "GoogleDriveWatchError")]
pub enum WatchError {
    #[error("Google signing keys unavailable")]
    KeysUnavailable,
    #[error("Drive returned an incomplete folder listing")]
    IncompleteListing,
    #[error("Drive repeated a folder page")]
    RepeatedPage,
    #[error("Drive watch has incompatible descendant settings")]
    Descendants,
    #[error("each connection needs its own Pub/Sub topic and push subscription")]
    SharedTopic,
    #[error("{count} Drive watches failed to sync. {first}")]
    Sync { count: usize, first: Error },
}

#[derive(Debug, thiserror::Error, Failure)]
#[error("{bot} isn't connected to {NAME}")]
#[failure(status = NOT_FOUND, name = "BotConnectionNotFoundError")]
pub struct NotConnected {
    pub bot: String,
}
