use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const OFFERED_MODELS: usize = 500;
const SHORT_TEXT: usize = 200;
const LONG_TEXT: usize = 1_000;
const ALTERNATIVES: usize = 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelAlternative {
    pub name: String,
    pub difference: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelChoice {
    pub model_id: String,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub best_for: String,
    #[serde(default)]
    pub alternatives: Vec<ModelAlternative>,
    #[serde(default)]
    pub deprecated: bool,
}

impl ModelChoice {
    pub fn is_valid(&self) -> bool {
        let named = |text: &str| !text.trim().is_empty() && text.len() <= SHORT_TEXT;
        let alternatives = self.alternatives.iter();

        named(&self.model_id)
            && named(&self.name)
            && self.summary.len() <= LONG_TEXT
            && self.best_for.len() <= LONG_TEXT
            && self.alternatives.len() <= ALTERNATIVES
            && alternatives.into_iter().all(|other| named(&other.name) && other.difference.len() <= LONG_TEXT)
    }
}

impl<Id: Into<String>> From<Id> for ModelChoice {
    fn from(model_id: Id) -> Self {
        let model_id = model_id.into();

        Self {
            name: model_id.clone(),
            model_id,
            summary: String::new(),
            best_for: String::new(),
            alternatives: Vec::new(),
            deprecated: false,
        }
    }
}
