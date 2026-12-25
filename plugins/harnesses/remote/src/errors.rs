use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum WorkerError {
    #[error("the worker's credential is missing or no longer valid")]
    #[failure(status = UNAUTHORIZED, name = "WorkerCredentialError")]
    Credential,
    #[error("the worker was revoked or doesn't match its pool")]
    #[failure(status = FORBIDDEN, name = "WorkerRefusedError")]
    Refused,
    #[error("no such worker has registered")]
    #[failure(status = NOT_FOUND, name = "WorkerNotFoundError")]
    NotFound,
    #[error("the worker's state doesn't allow this")]
    #[failure(status = CONFLICT, name = "WorkerConflictError")]
    Conflict,
    #[error("this turn has no computer, or the worker may not use it this way")]
    #[failure(status = NOT_FOUND, name = "ComputerNotOfferedError")]
    NoComputer,
    #[error("the message is out of order or differs from the one already received")]
    #[failure(status = CONFLICT, name = "MessageConflictError")]
    MessageConflict,
    #[error("the turn ended before it answered this message")]
    #[failure(status = GONE, name = "LeaseClosedError")]
    LeaseClosed,
    #[error("too many messages are waiting for this turn")]
    #[failure(status = TOO_MANY_REQUESTS, name = "LeaseBusyError")]
    LeaseBusy,
}

#[derive(Debug, thiserror::Error, Failure)]
pub enum DispatchError {
    #[error("{0}")]
    #[failure(permanent, name = "HarnessRequestError")]
    Refused(&'static str),
    #[error("{0}")]
    #[failure(name = "WorkerInterruptedError")]
    Interrupted(&'static str),
    #[error("no worker claimed the turn in time")]
    #[failure(name = "TimeoutError")]
    Unclaimed,
    #[error("the bot's computer wasn't ready in time")]
    #[failure(name = "TimeoutError")]
    Unprepared,
}

#[derive(Debug, thiserror::Error, Failure)]
pub enum AccountError {
    #[error("no worker offers this way to sign in right now")]
    #[failure(status = CONFLICT, name = "SignInNotOfferedError")]
    NotOffered,
    #[error("this bot is already signed in, or changing its account")]
    #[failure(status = CONFLICT, name = "AccountBusyError")]
    Busy,
    #[error("no sign-in is waiting for a code")]
    #[failure(status = CONFLICT, name = "SignInCodeUnwantedError")]
    NoCodeWanted,
    #[error("this change to the account was cancelled or has finished")]
    #[failure(status = NOT_FOUND, name = "AccountTaskNotFoundError")]
    Cancelled,
}
