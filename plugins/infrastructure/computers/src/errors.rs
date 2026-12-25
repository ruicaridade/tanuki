use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum ComputerError {
    #[error("{0}")]
    #[failure(name = "ComputerHostError")]
    Host(String),
    #[error("the computer didn't answer: {0}")]
    #[failure(name = "ComputerUnreachableError")]
    Unreachable(#[source] reqwest::Error),
    #[error("the computer answered {status}: {reason}")]
    #[failure(name = "ComputerRefusedError")]
    Refused { status: u16, reason: String },
    #[error("a certificate for the computer couldn't be made: {0}")]
    #[failure(name = "ComputerCertificateError")]
    Certificate(#[from] rcgen::Error),
    #[error("This bot has no computer yet.")]
    #[failure(status = NOT_FOUND, name = "ComputerNotFoundError")]
    NotFound,
    #[error("A sign-in is already under way.")]
    #[failure(status = CONFLICT, name = "ComputerLoginBusyError")]
    SigningIn,
    #[error("computers need TANUKI_SECRET_KEY to protect their access and logins")]
    #[failure(permanent, name = "ComputerSecretKeyError")]
    NoSecretKey,
}
