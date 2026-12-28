use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum MemoryError {
    #[error("no conversation {id:?} is in your memory")]
    #[failure(status = NOT_FOUND, name = "ConversationNotFoundError")]
    ConversationNotFound { id: String },
    #[error("facts can be used only when one known person is talking to you")]
    #[failure(status = CONFLICT)]
    PersonUnknown,
    #[error("no fact about this person has the ID {id}")]
    #[failure(status = NOT_FOUND)]
    FactNotFound { id: Uuid },
    #[error("you already keep {limit} facts about this person; forget some first")]
    #[failure(status = CONFLICT)]
    TooManyFacts { limit: i64 },
}
