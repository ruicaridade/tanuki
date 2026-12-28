use uuid::Uuid;

use crate::schema::{JsonObject, schema};

#[schema]
pub struct Conversation {
    pub bot_id: Uuid,
    pub plugin: String,
    pub event_type: String,
    pub payload: JsonObject,
}
