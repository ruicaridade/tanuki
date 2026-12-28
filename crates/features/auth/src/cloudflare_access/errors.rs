use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum AccessError {
    #[error("sign-in is temporarily unavailable")]
    #[failure(status = SERVICE_UNAVAILABLE, name = "SigningKeysUnavailableError")]
    SigningKeysUnavailable,
    #[error("the Access application isn't valid: {0}")]
    #[failure(permanent, name = "InvalidApplicationError")]
    InvalidApplication(String),
}
