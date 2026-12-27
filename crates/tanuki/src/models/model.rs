use sqlx::types::Json;

use crate::protocol::ThinkingLevel;

#[derive(Clone, Debug)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub description: String,
    pub runtime: String,
    pub provider_model: String,
    pub thinking: Option<Json<Vec<ThinkingLevel>>>,
    pub default_thinking: Option<Json<ThinkingLevel>>,
    pub is_default: bool,
}
