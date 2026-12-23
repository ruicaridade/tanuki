use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum AnswerError {
    #[error("Invalid or missing structured output.")]
    #[failure(permanent)]
    Unreadable,
    #[error("{0}")]
    #[failure(permanent)]
    Unusable(String),
}

impl AnswerError {
    pub fn because(reason: impl Into<String>) -> Self {
        Self::Unusable(reason.into())
    }
}
