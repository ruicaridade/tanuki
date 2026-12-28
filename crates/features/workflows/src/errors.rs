use tanuki::prelude::*;

const INVALID: &str = "Choose an action and a valid delivery option for this workflow.";

#[derive(Debug, thiserror::Error, Failure)]
pub enum WorkflowError {
    #[error("{0}")]
    #[failure(status = BAD_REQUEST, name = "InvalidWorkflowError")]
    Invalid(String),
    #[error("Choose an available output for step {position}.")]
    #[failure(status = BAD_REQUEST, name = "WorkflowDestinationError")]
    MissingDestination { position: usize },
    #[error("Check the destination for step {position} and @{bot}'s connection and write access.")]
    #[failure(status = BAD_REQUEST, name = "WorkflowDestinationError")]
    RefusedDestination { position: usize, bot: String },
    #[error("no subscription {id} belongs to you")]
    #[failure(status = NOT_FOUND, name = "SubscriptionNotFoundError")]
    NotFound { id: Uuid },
    #[error("the subscription was refused: System rules are read-only.")]
    #[failure(status = FORBIDDEN, name = "SubscriptionRefusedError")]
    ReadOnly,
}

impl WorkflowError {
    pub fn invalid() -> Self {
        Self::Invalid(INVALID.to_owned())
    }

    pub fn because(reason: impl Into<String>) -> Self {
        Self::Invalid(reason.into())
    }
}
