use uuid::Uuid;

use crate::schema::{JsonObject, schema};

#[schema]
pub struct Conversation {
    pub bot_id: Uuid,
    pub plugin: String,
    pub event_type: String,
    #[schema(value_type = Object)]
    pub payload: JsonObject,
}
