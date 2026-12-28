use std::error::Error;

use async_trait::async_trait;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tanuki_protocol::read_arguments;
use tanuki_provider::{ToolAnnotations, ToolCall, ToolContent, ToolDefinition};
use thiserror::Error;

use super::schema::parameters;

#[async_trait]
pub trait Tool: Send + Sync {
    fn definition(&self) -> ToolDefinition;

    async fn call(&self, call: &ToolCall) -> Result<Vec<ToolContent>, ToolError>;
}

#[derive(Debug, Error)]
pub enum ToolError {
    #[error("{0}")]
    Told(String),
    #[error("the tool reported an error")]
    Reported(Vec<ToolContent>),
    #[error("the tool failed: {0}")]
    Hidden(Box<dyn Error + Send + Sync>),
    #[error("{0}")]
    CutOff(String),
}

impl ToolError {
    pub fn told(reason: impl Into<String>) -> Self {
        Self::Told(reason.into())
    }

    pub fn hidden(error: impl Error + Send + Sync + 'static) -> Self {
        Self::Hidden(Box::new(error))
    }
}

pub fn define<Arguments: JsonSchema>(name: &str, description: &str) -> ToolDefinition {
    ToolDefinition {
        name: name.to_owned(),
        description: description.to_owned(),
        parameters: parameters::<Arguments>(),
        annotations: ToolAnnotations::default(),
    }
}

pub fn arguments<Arguments: DeserializeOwned>(call: &ToolCall) -> Result<Arguments, ToolError> {
    read_arguments(&Value::Object(call.arguments.clone()))
        .map_err(|error| ToolError::Told(format!("failed to parse tool arguments: {error}")))
}
