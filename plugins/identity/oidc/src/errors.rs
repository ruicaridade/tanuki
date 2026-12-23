use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum OidcError {
    #[error("the identity provider couldn't be reached; try again shortly")]
    #[failure(status = SERVICE_UNAVAILABLE, name = "OidcProviderError")]
    ProviderUnavailable,
}
