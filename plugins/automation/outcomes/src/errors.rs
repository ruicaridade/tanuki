use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum OutcomeError {
    #[error("A turn is required")]
    #[failure(name = "OutcomeUnavailableError")]
    TurnRequired,
    #[error("Record evidence in the original visibility scope")]
    #[failure(name = "OutcomeUnavailableError")]
    OutOfScope,
}
