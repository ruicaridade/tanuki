mod bedrock;
mod choices;
mod pricing;
mod settings;
mod thinking;

pub use bedrock::BedrockModels;
pub use choices::{BedrockChoice, ReasoningStyle};
pub use pricing::{Price, Pricing};
pub use settings::{BedrockSettings, aws_configuration};

use rig_bedrock::completion::PROVIDER_NAME;
use rig_core::DynModel;
use rig_core::catalog::ModelSpec;
use rig_core::completion::{CacheRetention, CompletionRequest, CompletionResponse, OnUnsupported};
use rig_core::error::ProviderError;
use rig_core::message::turn_failure;
use rig_core::operation::Completion;
use rig_core::providers::registry::ProviderId;
use serde_json::Value;
use tanuki_protocol::BotThinking;
use thiserror::Error;

pub const UNKNOWN_CONTEXT_WINDOW: u32 = 200_000;

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("the model provider couldn't answer: {0}")]
    Provider(#[from] Box<ProviderError>),
    #[error("the model's answer can't be used: {0}")]
    Answer(String),
}

impl ModelError {
    pub fn is_permanent(&self) -> bool {
        match self {
            Self::Provider(error) => {
                let refused = error.provider_response_status().is_some_and(|status| status.is_client_error());

                (refused && !error.is_retryable()) || matches!(**error, ProviderError::UnsupportedOption(_))
            }
            Self::Answer(_) => false,
        }
    }
}

pub trait Models: Send + Sync {
    fn select(&self, model: &str, thinking: BotThinking) -> ChatModel;
}

#[derive(Clone)]
pub struct ChatModel {
    id: String,
    connection: DynModel<Completion>,
    cache: CacheRetention,
    fields: Option<Value>,
    priced_like: Option<String>,
}

impl ChatModel {
    pub fn new(id: impl Into<String>, connection: impl Into<DynModel<Completion>>) -> Self {
        Self {
            id: id.into(),
            connection: connection.into(),
            cache: CacheRetention::Short,
            fields: None,
            priced_like: None,
        }
    }

    pub fn with_cache(self, cache: CacheRetention) -> Self {
        Self { cache, ..self }
    }

    pub fn priced_like(self, model: impl Into<String>) -> Self {
        Self { priced_like: Some(model.into()), ..self }
    }

    pub fn with_fields(mut self, fields: Value) -> Self {
        match (&mut self.fields, fields) {
            (Some(Value::Object(known)), Value::Object(added)) => known.extend(added),
            (known, fields) => *known = Some(fields),
        }

        self
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn spec(&self) -> Option<ModelSpec> {
        self.connection.spec().cloned().or_else(|| {
            let mut spec = ModelSpec::new(ProviderId::catalog(PROVIDER_NAME)?, &self.id);
            spec.context_window = Some(pricing::context_window(&self.id).unwrap_or(UNKNOWN_CONTEXT_WINDOW));
            Some(spec)
        })
    }

    pub async fn ask(&self, request: CompletionRequest) -> Result<CompletionResponse, ModelError> {
        let mut request = request.cache(self.cache).on_unsupported(OnUnsupported::Ignore);
        if let Some(fields) = &self.fields {
            request = request.additional_params(fields.clone());
        }

        let response = self.connection.call(request).await.map_err(Box::new)?;
        let failure =
            turn_failure(&response.choice, Some(&response.stop()), response.finish_reason().as_ref());

        match failure {
            Some(reason) => Err(ModelError::Answer(reason)),
            None => Ok(response),
        }
    }
}
