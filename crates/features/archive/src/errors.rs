use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum ArchiveError {
    #[error("{reason}")]
    #[failure(name = "ArchiveError")]
    Upload { reason: String },
}
