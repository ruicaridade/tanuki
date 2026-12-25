use serde_json::{Value, json};
use tanuki_provider::{BotThinking, ModelChoice, Price};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReasoningStyle {
    OutputConfig,
    Reasoning,
    ReasoningEffort,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BedrockChoice {
    pub model: ModelChoice,
    pub reasoning: ReasoningStyle,
    pub fast: String,
    pub deep: String,
    pub like: Option<String>,
    pub price: Option<Price>,
}

impl BedrockChoice {
    pub fn new(model: impl Into<ModelChoice>, reasoning: ReasoningStyle) -> Self {
        Self {
            model: model.into(),
            reasoning,
            fast: "medium".to_owned(),
            deep: "xhigh".to_owned(),
            like: None,
            price: None,
        }
    }

    pub fn with_efforts(self, fast: impl Into<String>, deep: impl Into<String>) -> Self {
        Self { fast: fast.into(), deep: deep.into(), ..self }
    }

    pub fn like(self, model_id: impl Into<String>) -> Self {
        Self { like: Some(model_id.into()), ..self }
    }

    pub fn with_price(self, price: Price) -> Self {
        Self { price: Some(price), ..self }
    }

    pub fn request_fields(&self, thinking: BotThinking) -> Value {
        let effort = match thinking {
            BotThinking::Fast => &self.fast,
            BotThinking::Deep => &self.deep,
        };

        match self.reasoning {
            ReasoningStyle::Reasoning => json!({"reasoning": {"effort": effort}}),
            ReasoningStyle::ReasoningEffort => json!({"reasoning_effort": effort}),
            ReasoningStyle::OutputConfig => json!({"output_config": {"effort": effort}}),
        }
    }
}
