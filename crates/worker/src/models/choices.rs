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
}

impl BedrockChoice {
    pub fn new(model_id: impl Into<String>, reasoning: ReasoningStyle) -> Self {
        Self { model_id: model_id.into(), reasoning, fast: "medium".to_owned(), deep: "xhigh".to_owned() }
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
