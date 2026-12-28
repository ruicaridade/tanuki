use tanuki_plugin::protocol::PluginFailure;
use tanuki_plugin::{Refusal, WriteOutcome};

use crate::catalog::{AppSlug, ToolSlug};

#[derive(Debug, thiserror::Error)]
pub enum ComposioError {
    #[error("Composio may have run this: {reason}. Check the app before trying it again")]
    Uncertain { reason: String },
    #[error("Composio is unavailable: {reason}")]
    Unavailable { reason: String },
    #[error("Composio refused the request: {reason}")]
    Refused { reason: String },
    #[error("{tool} failed: {reason}")]
    Failed { tool: ToolSlug, reason: String },
    #[error("Composio has no tool named {tool}; find one with composio_search_tools")]
    UnknownTool { tool: ToolSlug },
    #[error("{tool} runs code or manages Composio itself, which bots can't do")]
    Blocked { tool: ToolSlug },
    #[error("{app} runs code or manages Composio itself, which bots can't do")]
    BlockedApp { app: AppSlug },
    #[error("{app} has no active account in Composio; an admin can connect one on this bot's Apps tab")]
    NotConnected { app: AppSlug },
    #[error("{app} has several accounts, so name one of them as the account: {accounts}")]
    AccountNeeded { app: AppSlug, accounts: String },
    #[error("{app} has no active account '{account}'; choose one of: {accounts}")]
    AccountUnknown { app: AppSlug, account: String, accounts: String },
    #[error("the {what} is over the limit of {limit} characters")]
    TooLarge { what: &'static str, limit: usize },
    #[error("{bot} has no Composio connection")]
    NotAssigned { bot: String },
    #[error("the Composio address must use HTTPS or loopback")]
    Address,
}

impl ComposioError {
    pub fn new(outcome: WriteOutcome, reason: impl Into<String>) -> Self {
        let reason = reason.into();

        match outcome {
            WriteOutcome::Uncertain => Self::Uncertain { reason },
            WriteOutcome::Unavailable => Self::Unavailable { reason },
            WriteOutcome::Refused => Self::Refused { reason },
        }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Uncertain { .. } | Self::Unavailable { .. } | Self::Refused { .. } => Some(502),
            Self::BlockedApp { .. } => Some(422),
            Self::NotAssigned { .. } => Some(404),
            Self::Failed { .. }
            | Self::UnknownTool { .. }
            | Self::Blocked { .. }
            | Self::NotConnected { .. }
            | Self::AccountNeeded { .. }
            | Self::AccountUnknown { .. }
            | Self::TooLarge { .. }
            | Self::Address => None,
        }
    }
}

impl From<ComposioError> for Refusal {
    fn from(error: ComposioError) -> Self {
        let (permanent, unwritten) = match &error {
            ComposioError::Uncertain { .. } | ComposioError::BlockedApp { .. } | ComposioError::Address => {
                (true, false)
            }
            ComposioError::Unavailable { .. } => (false, true),
            ComposioError::Failed { .. } | ComposioError::NotAssigned { .. } => (false, false),
            ComposioError::Refused { .. }
            | ComposioError::UnknownTool { .. }
            | ComposioError::Blocked { .. }
            | ComposioError::NotConnected { .. }
            | ComposioError::AccountNeeded { .. }
            | ComposioError::AccountUnknown { .. }
            | ComposioError::TooLarge { .. } => (true, true),
        };
        Self(PluginFailure { message: error.to_string(), permanent, unwritten })
    }
}
