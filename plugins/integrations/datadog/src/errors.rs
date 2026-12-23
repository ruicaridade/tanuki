use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum DatadogError {
    #[error("Datadog couldn't {action}: {reason}")]
    #[failure(name = "DatadogRequestError")]
    Request { action: String, reason: String },
}
