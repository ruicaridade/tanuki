use serde_json::{Value, json};
use tanuki_protocol::BotThinking;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReasoningStyle {
    OutputConfig,
    Reasoning,
    ReasoningEffort,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BedrockChoice {
    pub model_id: String,
    pub reasoning: ReasoningStyle,
    pub fast: String,
    pub deep: String,
    pub like: Option<String>,
}

impl BedrockChoice {
    pub fn new(model_id: impl Into<String>, reasoning: ReasoningStyle) -> Self {
        Self {
            model_id: model_id.into(),
            reasoning,
            fast: "medium".to_owned(),
            deep: "xhigh".to_owned(),
            like: None,
        }
    }

    pub fn with_efforts(self, fast: impl Into<String>, deep: impl Into<String>) -> Self {
        Self { fast: fast.into(), deep: deep.into(), ..self }
    }

    pub fn like(self, model_id: impl Into<String>) -> Self {
        Self { like: Some(model_id.into()), ..self }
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
