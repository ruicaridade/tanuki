use serde_json::{Value, json};
use tanuki_protocol::BotThinking;

const BINDING_MODELS: [&str; 2] = ["anthropic.claude-haiku-5-5", "anthropic.claude-opus-5-5"];
const BINDING_BETA: &str = "thinking-binding-controls-2026-08-01";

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
        Self {
            model_id: model_id.into(),
            reasoning,
            fast: "medium".to_owned(),
            deep: "xhigh".to_owned(),
        }
    }

    pub fn request_fields(&self, thinking: BotThinking) -> Value {
        let effort = match thinking {
            BotThinking::Fast => &self.fast,
            BotThinking::Deep => &self.deep,
        };

        match self.reasoning {
            ReasoningStyle::Reasoning => json!({"reasoning": {"effort": effort}}),
            ReasoningStyle::ReasoningEffort => json!({"reasoning_effort": effort}),
            ReasoningStyle::OutputConfig if self.binds_thinking() => json!({
                "output_config": {"effort": effort},
                "anthropic_beta": [BINDING_BETA],
                "thinking": {
                    "type": "adaptive",
                    "block_binding": {"prefix_mismatch_behavior": "drop_block"},
                },
            }),
            ReasoningStyle::OutputConfig => json!({"output_config": {"effort": effort}}),
        }
    }

    fn binds_thinking(&self) -> bool {
        BINDING_MODELS.iter().any(|model| self.model_id.ends_with(model))
    }
}
