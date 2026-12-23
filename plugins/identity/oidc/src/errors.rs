use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum OidcError {
    #[error("the identity provider couldn't be reached: {reason}")]
    #[failure(status = SERVICE_UNAVAILABLE, name = "OidcProviderError")]
    ProviderUnavailable { reason: String },
}
