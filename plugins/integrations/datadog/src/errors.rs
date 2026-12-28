use tanuki_plugin::Refusal;

#[derive(Debug, thiserror::Error)]
pub enum DatadogError {
    #[error("Datadog couldn't {action}: {reason}")]
    Request { action: String, reason: String },
    #[error("the query leaves a quote, parenthesis or backslash open; close it and search again")]
    Unbalanced,
}

impl From<DatadogError> for Refusal {
    fn from(error: DatadogError) -> Self {
        Self::new(error)
    }
}
