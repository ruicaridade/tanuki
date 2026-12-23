use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum MemoryError {
    #[error("no conversation {id:?} is in your memory")]
    #[failure(status = NOT_FOUND, name = "ConversationNotFoundError")]
    ConversationNotFound { id: String },
}
