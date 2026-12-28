use std::sync::Arc;

use async_trait::async_trait;
use rig_core::DynModel;
use rig_core::catalog::ModelSpec;
use rig_core::completion::{CacheRetention, CompletionRequest, CompletionResponse, Effort, OnUnsupported};
use rig_core::error::ProviderError;
use rig_core::message::turn_failure;
use rig_core::operation::Completion;
use rig_core::providers::registry::ProviderId;
use rust_decimal::Decimal;
use serde_json::Value;
use tanuki_protocol::TurnUsage;
use thiserror::Error;

use crate::price::{Price, listed_context_window, listed_cost};

pub const UNKNOWN_CONTEXT_WINDOW: u32 = 200_000;

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("the model provider couldn't answer: {0}")]
    Provider(#[from] Box<ProviderError>),
    #[error("the model's answer can't be used: {0}")]
    Answer(String),
    #[error("the provider doesn't have the model {0:?}")]
    Unknown(String),
    #[error("{0}")]
    Refused(String),
    #[error("the model provider's program disconnected: {0}")]
    Disconnected(String),
}

impl ModelError {
    pub fn is_overflow(&self) -> bool {
        matches!(self, Self::Provider(error) if error.report().is_context_overflow())
    }

    pub fn is_permanent(&self) -> bool {
        match self {
            Self::Provider(error) => {
                let refused = error.provider_response_status().is_some_and(|status| status.is_client_error());

                (refused && !error.is_retryable()) || matches!(**error, ProviderError::UnsupportedOption(_))
            }
            Self::Answer(_) | Self::Disconnected(_) => false,
            Self::Unknown(_) | Self::Refused(_) => true,
        }
    }
}

#[async_trait]
pub trait Chat: Send + Sync {
    fn name(&self) -> &str;

    async fn ask(&self, request: CompletionRequest) -> Result<CompletionResponse, ModelError>;
}

#[derive(Clone)]
enum Connection {
    Rig(DynModel<Completion>),
    Chat(Arc<dyn Chat>),
}

impl Connection {
    fn name(&self) -> &str {
        match self {
            Self::Rig(model) => model.name(),
            Self::Chat(chat) => chat.name(),
        }
    }

    fn spec(&self) -> Option<&ModelSpec> {
        match self {
            Self::Rig(model) => model.spec(),
            Self::Chat(_) => None,
        }
    }

    async fn ask(&self, request: CompletionRequest) -> Result<CompletionResponse, ModelError> {
        match self {
            Self::Rig(model) => Ok(model.call(request).await.map_err(Box::new)?),
            Self::Chat(chat) => chat.ask(request).await,
        }
    }
}

#[derive(Clone)]
pub struct ChatModel {
    id: String,
    connection: Connection,
    cache: CacheRetention,
    effort: Option<Effort>,
    fields: Option<Value>,
    context_window: Option<u32>,
    price: Option<Price>,
    price_catalogue: Option<String>,
    priced_like: Option<String>,
}

impl ChatModel {
    pub fn new(id: impl Into<String>, model: impl Into<DynModel<Completion>>) -> Self {
        Self::over(id.into(), Connection::Rig(model.into()))
    }

    pub fn from_chat(id: impl Into<String>, chat: impl Chat + 'static) -> Self {
        Self::over(id.into(), Connection::Chat(Arc::new(chat)))
    }

    fn over(id: String, connection: Connection) -> Self {
        Self {
            id,
            connection,
            cache: CacheRetention::Short,
            effort: None,
            fields: None,
            context_window: None,
            price: None,
            price_catalogue: None,
            priced_like: None,
        }
    }

    pub fn with_cache(self, cache: CacheRetention) -> Self {
        Self { cache, ..self }
    }

    pub fn with_effort(self, effort: Option<Effort>) -> Self {
        Self { effort, ..self }
    }

    pub fn with_context_window(self, tokens: u32) -> Self {
        Self { context_window: Some(tokens), ..self }
    }

    pub fn with_price(self, price: Price) -> Self {
        Self { price: Some(price), ..self }
    }

    pub fn with_price_catalogue(self, catalogue: impl Into<String>) -> Self {
        Self { price_catalogue: Some(catalogue.into()), ..self }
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
        let mut spec = match self.connection.spec() {
            Some(spec) => spec.clone(),
            None => {
                let mut spec = ModelSpec::new(ProviderId::declare(self.connection.name()).ok()?, &self.id);
                let listed = self.price_catalogue.as_deref();
                let window = listed.and_then(|catalogue| listed_context_window(catalogue, &self.id));
                spec.context_window = Some(window.unwrap_or(UNKNOWN_CONTEXT_WINDOW));
                spec
            }
        };
        spec.context_window = self.context_window.or(spec.context_window);

        Some(spec)
    }

    pub fn cost(&self, usage: &TurnUsage) -> Option<Decimal> {
        if let Some(price) = self.price {
            return Some(price.cost(usage));
        }

        let catalogue = self.price_catalogue.as_deref()?;
        listed_cost(catalogue, &self.id, usage)
            .or_else(|| listed_cost(catalogue, self.priced_like.as_deref()?, usage))
    }

    pub async fn ask(&self, request: CompletionRequest) -> Result<CompletionResponse, ModelError> {
        let mut request = request.cache(self.cache).on_unsupported(OnUnsupported::Ignore);
        if let Some(effort) = self.effort {
            request = request.reasoning(effort);
        }
        if let Some(fields) = &self.fields {
            request = request.additional_params(fields.clone());
        }

        let response = self.connection.ask(request).await?;
        let failure =
            turn_failure(&response.choice, Some(&response.stop()), response.finish_reason().as_ref());

        match failure {
            Some(reason) => Err(ModelError::Answer(reason)),
            None => Ok(response),
        }
    }
}
