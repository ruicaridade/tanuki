use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum ThreadError {
    #[error("This thread is unavailable.")]
    #[failure(status = NOT_FOUND, name = "ThreadNotFoundError")]
    NotFound,
    #[error("This bot doesn't lead a team called {name:?}.")]
    #[failure(status = NOT_FOUND, name = "ThreadTeamNotFoundError")]
    TeamNotFound { name: String },
    #[error("Wait for the bot to finish before starting fresh.")]
    #[failure(status = CONFLICT, name = "ThreadWorkingError")]
    Working,
}
