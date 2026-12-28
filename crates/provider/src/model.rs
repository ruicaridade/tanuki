use std::sync::Arc;

use rust_decimal::Decimal;
use tanuki_protocol::TurnUsage;

use crate::chat::{Chat, ChatReply, ChatRequest};
use crate::error::ModelError;
use crate::price::{Price, listed_context_window, listed_cost};

pub const UNKNOWN_CONTEXT_WINDOW: u32 = 200_000;

#[derive(Clone)]
pub struct ChatModel {
    id: String,
    chat: Arc<dyn Chat>,
    context_window: Option<u32>,
    output_limit: Option<u32>,
    price: Option<Price>,
    price_catalogue: Option<String>,
    priced_like: Option<String>,
}

impl ChatModel {
    pub fn new(id: impl Into<String>, chat: impl Chat + 'static) -> Self {
        Self {
            id: id.into(),
            chat: Arc::new(chat),
            context_window: None,
            output_limit: None,
            price: None,
            price_catalogue: None,
            priced_like: None,
        }
    }

    pub fn with_context_window(self, tokens: u32) -> Self {
        Self { context_window: Some(tokens), ..self }
    }

    pub fn with_output_limit(self, tokens: u32) -> Self {
        Self { output_limit: Some(tokens), ..self }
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

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn context_window(&self) -> u32 {
        let listed = || listed_context_window(self.price_catalogue.as_deref()?, &self.id);
        self.context_window.or_else(listed).unwrap_or(UNKNOWN_CONTEXT_WINDOW)
    }

    pub fn output_limit(&self) -> Option<u32> {
        self.output_limit
    }

    pub fn cost(&self, usage: &TurnUsage) -> Option<Decimal> {
        if let Some(price) = self.price {
            return Some(price.cost(usage));
        }

        let catalogue = self.price_catalogue.as_deref()?;
        listed_cost(catalogue, &self.id, usage)
            .or_else(|| listed_cost(catalogue, self.priced_like.as_deref()?, usage))
    }

    pub async fn ask(&self, request: ChatRequest) -> Result<ChatReply, ModelError> {
        self.chat.ask(request).await
    }
}
