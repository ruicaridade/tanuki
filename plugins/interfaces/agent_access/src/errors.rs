use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum TokenError {
    #[error("this token is unknown, expired or revoked")]
    #[failure(status = UNAUTHORIZED, name = "AgentTokenRefusedError")]
    Refused,
    #[error("there is no such token")]
    #[failure(status = NOT_FOUND, name = "AgentTokenNotFoundError")]
    NotFound,
    #[error("you can have {limit} tokens at most; revoke one first")]
    #[failure(status = CONFLICT, name = "AgentTokenLimitError")]
    TooMany { limit: i64 },
}
