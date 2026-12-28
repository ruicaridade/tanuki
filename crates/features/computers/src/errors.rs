use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum ComputerError {
    #[error("{0}")]
    #[failure(name = "ComputerHostError")]
    Computer(String),
    #[error("what runs the computers can't be reached right now")]
    #[failure(name = "ComputerAdapterUnreachableError")]
    AdapterUnreachable,
    #[error("what runs the computers answered: {0}")]
    #[failure(name = "ComputerAdapterError")]
    Adapter(String),
    #[error("{0}")]
    #[failure(permanent, name = "ComputerSettingsError")]
    Settings(&'static str),
    #[error("the client for what runs the computers can't start: {0}")]
    #[failure(permanent, name = "ComputerClientError")]
    Client(#[source] reqwest::Error),
    #[error("the computer isn't running")]
    #[failure(name = "ComputerNotRunningError")]
    NotRunning,
    #[error("the computer didn't answer: {0}")]
    #[failure(name = "ComputerUnreachableError")]
    Unanswered(String),
    #[error("the request to the computer isn't valid: {0}")]
    #[failure(name = "ComputerRequestError")]
    Request(#[source] axum::http::Error),
    #[error("the computer answered {status}: {reason}")]
    #[failure(name = "ComputerRefusedError")]
    Refused { status: u16, reason: String },
    #[error("a certificate for the computer couldn't be made: {0}")]
    #[failure(name = "ComputerCertificateError")]
    Certificate(#[from] rcgen::Error),
    #[error("This bot has no computer yet.")]
    #[failure(status = NOT_FOUND, name = "ComputerNotFoundError")]
    NotFound,
    #[error("you can't watch this browser")]
    #[failure(status = NOT_FOUND, name = "BrowserViewNotFoundError")]
    NoSuchView,
    #[error("this browser is being watched in too many places already")]
    #[failure(status = TOO_MANY_REQUESTS, name = "BrowserViewersError")]
    TooManyViewers,
    #[error(
        "a person is using the browser right now, so this step wasn't done; ask_owner_for_help waits \
        until they hand it back"
    )]
    #[failure(name = "BrowserHeldError")]
    Held,
    #[error("a person used the browser since your last step; look again, or read the page first")]
    #[failure(name = "BrowserChangedError")]
    Changed,
    #[error("{0}")]
    #[failure(name = "BrowserActionError")]
    Browser(String),
    #[error("the browser's answer couldn't be read")]
    #[failure(name = "BrowserAnswerError")]
    Unreadable,
    #[error("the browser sent no picture")]
    #[failure(name = "BrowserPictureError")]
    NoPicture,
    #[error("the browser stopped answering")]
    #[failure(name = "BrowserSilentError")]
    Silent,
    #[error("you can only wait for your owner in a conversation or an automation")]
    #[failure(name = "BrowserHelpError")]
    CannotWait,
    #[error("the browser can't be shown: {0}")]
    #[failure(name = "BrowserViewError")]
    View(String),
    #[error("computers need TANUKI_SECRET_KEY to protect the access to them")]
    #[failure(permanent, name = "ComputerSecretKeyError")]
    NoSecretKey,
}
