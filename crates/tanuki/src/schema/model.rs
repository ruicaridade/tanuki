use crate::protocol::{ModelChoice, ThinkingLevel};
use crate::schema::schema;
use crate::text;

text!(pub ModelId(1..=300));
text!(pub ModelName(1..=100, trim));
text!(pub ModelDescription(0..=1000, trim));
text!(pub RuntimeName(1..=63) matching r"^[a-z][a-z0-9_-]{0,62}$");
text!(pub ProviderModelId(1..=200, trim));

#[schema]
pub struct ModelCreate {
    pub name: ModelName,
    #[serde(default)]
    pub description: Option<ModelDescription>,
    pub runtime: RuntimeName,
    pub provider_model: ProviderModelId,
    #[serde(default)]
    #[garde(length(max = 20))]
    pub thinking: Option<Vec<ThinkingLevel>>,
    #[serde(default)]
    pub default_thinking: Option<ThinkingLevel>,
}

#[schema]
pub struct ModelDefaultUpdate {
    pub model_id: ModelId,
}

#[schema]
pub struct ModelDetail {
    pub id: String,
    pub name: String,
    pub description: String,
    pub runtime: String,
    pub provider_model: String,
    pub thinking: Option<Vec<ThinkingLevel>>,
    pub default_thinking: Option<ThinkingLevel>,
    pub default: bool,
    pub offered: bool,
    pub bots: Vec<String>,
}

#[schema]
pub struct ModelProviderListItem {
    pub runtime: String,
    pub unlisted: bool,
    pub models: Vec<ModelChoice>,
}
