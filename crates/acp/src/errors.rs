use std::io;

use thiserror::Error;

use crate::protocol::Failure;

const RESOURCE_NOT_FOUND: i32 = -32002;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const INTERNAL_ERROR: i32 = -32603;
const REQUEST_CANCELLED: i32 = -32800;

pub type Result<T, E = AdapterError> = std::result::Result<T, E>;

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("{0}")]
    Settings(#[from] envy::Error),
    #[error("TANUKI_URL must use HTTPS or loopback, without credentials, a query or a fragment")]
    Address,
    #[error("TANUKI_TOKEN isn't a token from Tanuki's Agent access page")]
    Token,
    #[error("Tanuki refused the token. Create a new one on its Agent access page and set TANUKI_TOKEN.")]
    TokenRefused,
    #[error("Tanuki couldn't be reached. Check that it's running and that TANUKI_URL is right.")]
    Unreachable,
    #[error("Tanuki lost the connection while taking the message, so it may or may not have arrived.")]
    MessageUncertain,
    #[error("Tanuki stopped answering. The bot may still finish, so ask it again later.")]
    ReplyLost,
    #[error("{0}")]
    Refused(String),
    #[error("Tanuki sent an answer this version of tanuki-acp doesn't understand: {0}")]
    Unreadable(#[from] serde_json::Error),
    #[error("you can't use any bots yet")]
    NoBots,
    #[error("no bot you can use is named '{0}'")]
    UnknownBot(String),
    #[error("there is no session '{0}'")]
    UnknownSession(String),
    #[error("there is no option '{0}'")]
    UnknownOption(String),
    #[error("the bots only take text")]
    Unsupported,
    #[error("the message was dropped before the bot got it")]
    Dropped,
    #[error("the message is empty")]
    EmptyMessage,
    #[error("the folder for sessions can't be used: {0}")]
    Storage(#[from] io::Error),
    #[error("the editor couldn't be read: {0}")]
    Input(#[source] io::Error),
    #[error("the editor closed the connection")]
    EditorGone,
    #[error("the editor refused: {0}")]
    EditorRefused(String),
    #[error("the message doesn't follow the Agent Client Protocol: {0}")]
    Malformed(#[source] serde_json::Error),
    #[error("tanuki-acp doesn't support '{0}'")]
    UnknownMethod(String),
}

impl AdapterError {
    pub fn is_temporary(&self) -> bool {
        matches!(self, Self::Unreachable)
    }

    pub fn failure(&self) -> Failure {
        Failure { code: self.code(), message: self.to_string() }
    }

    fn code(&self) -> i32 {
        match self {
            Self::UnknownMethod(_) => METHOD_NOT_FOUND,
            Self::UnknownSession(_) => RESOURCE_NOT_FOUND,
            Self::Dropped => REQUEST_CANCELLED,
            Self::Malformed(_)
            | Self::UnknownBot(_)
            | Self::UnknownOption(_)
            | Self::Unsupported
            | Self::EmptyMessage => INVALID_PARAMS,
            _ => INTERNAL_ERROR,
        }
    }
}
