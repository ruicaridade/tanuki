use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum ThreadError {
    #[error("This thread is unavailable.")]
    #[failure(status = NOT_FOUND, name = "ThreadNotFoundError")]
    NotFound,
    #[error("Wait for the bot to finish before settling this thread.")]
    #[failure(status = CONFLICT, name = "ThreadWorkingError")]
    Working,
}
