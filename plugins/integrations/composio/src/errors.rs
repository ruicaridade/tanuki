use tanuki::failures::WriteOutcome;
use tanuki::prelude::*;

use crate::catalog::{AppSlug, ToolSlug};

#[derive(Debug, thiserror::Error, Failure)]
pub enum ComposioError {
    #[error("Composio may have run this: {reason}. Check the app before trying it again")]
    #[failure(status = BAD_GATEWAY, permanent, name = "ComposioUncertainError")]
    Uncertain { reason: String },
    #[error("Composio is unavailable: {reason}. Nothing was run")]
    #[failure(status = BAD_GATEWAY, unwritten, name = "ComposioUnavailableError")]
    Unavailable { reason: String },
    #[error("Composio refused the request: {reason}. Nothing was run")]
    #[failure(status = BAD_GATEWAY, unwritten, permanent, name = "ComposioRefusedError")]
    Refused { reason: String },
    #[error("{tool} failed: {reason}")]
    #[failure(name = "ComposioToolFailedError")]
    Failed { tool: ToolSlug, reason: String },
    #[error("Composio has no tool named {tool}; find one with composio_search_tools")]
    #[failure(unwritten, permanent, name = "ComposioToolUnknownError")]
    UnknownTool { tool: ToolSlug },
    #[error("{tool} runs code or manages Composio itself, which bots can't do")]
    #[failure(unwritten, permanent, name = "ComposioToolBlockedError")]
    Blocked { tool: ToolSlug },
    #[error("{app} runs code or manages Composio itself, which bots can't do")]
    #[failure(status = UNPROCESSABLE_ENTITY, permanent, name = "ComposioAppBlockedError")]
    BlockedApp { app: AppSlug },
    #[error("{app} has no active account in Composio; an admin can connect one on this bot's Apps tab")]
    #[failure(unwritten, permanent, name = "ComposioAppNotConnectedError")]
    NotConnected { app: AppSlug },
    #[error("{app} has several accounts, so name one of them as the account: {accounts}")]
    #[failure(unwritten, permanent, name = "ComposioAccountNeededError")]
    AccountNeeded { app: AppSlug, accounts: String },
    #[error("{app} has no active account '{account}'; choose one of: {accounts}")]
    #[failure(unwritten, permanent, name = "ComposioAccountUnknownError")]
    AccountUnknown { app: AppSlug, account: String, accounts: String },
    #[error("the {what} is over the limit of {limit} characters")]
    #[failure(unwritten, permanent, name = "ComposioTooLargeError")]
    TooLarge { what: &'static str, limit: usize },
    #[error("{bot} has no Composio connection")]
    #[failure(status = NOT_FOUND, name = "ComposioNotAssignedError")]
    NotAssigned { bot: String },
    #[error("the Composio address must use HTTPS or loopback")]
    #[failure(permanent, name = "ComposioAddressError")]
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
}
