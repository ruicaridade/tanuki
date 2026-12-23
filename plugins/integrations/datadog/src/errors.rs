use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum DatadogError {
    #[error("Datadog couldn't {action}: {reason}")]
    #[failure(name = "DatadogRequestError")]
    Request { action: String, reason: String },
    #[error("the query leaves a quote, parenthesis or backslash open; close it and search again")]
    #[failure(name = "DatadogQueryError")]
    Unbalanced,
}
