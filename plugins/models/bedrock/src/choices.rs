use serde_json::{Value, json};
use tanuki_provider::{ModelChoice, Price, ThinkingLevel};

const LEVELS: [&str; 4] = ["low", "medium", "high", "xhigh"];
const DEFAULT: &str = "medium";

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
    pub like: Option<String>,
    pub price: Option<Price>,
}

impl BedrockChoice {
    pub fn new(model: impl Into<ModelChoice>, reasoning: ReasoningStyle) -> Self {
        let mut model = model.into();

        if model.thinking.is_empty() {
            model = model.with_thinking(LEVELS, Some(DEFAULT));
        }

        Self { model, reasoning, like: None, price: None }
    }

    pub fn with_thinking<Level: AsRef<str>>(
        self,
        levels: impl IntoIterator<Item = Level>,
        default: &str,
    ) -> Self {
        Self { model: self.model.with_thinking(levels, Some(default)), ..self }
    }

    pub fn like(self, model_id: impl Into<String>) -> Self {
        Self { like: Some(model_id.into()), ..self }
    }

    pub fn with_price(self, price: Price) -> Self {
        Self { price: Some(price), ..self }
    }

    pub fn request_fields(&self, thinking: Option<&ThinkingLevel>) -> Option<Value> {
        let effort = thinking.or(self.model.default_thinking.as_ref())?;

        Some(match self.reasoning {
            ReasoningStyle::Reasoning => json!({"reasoning": {"effort": effort}}),
            ReasoningStyle::ReasoningEffort => json!({"reasoning_effort": effort}),
            ReasoningStyle::OutputConfig => json!({"output_config": {"effort": effort}}),
        })
    }
}
