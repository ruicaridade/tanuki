use chrono::{DateTime, Utc};
use sqlx::types::Json;
use uuid::Uuid;

use crate::schema::JsonObject;
use crate::schema::connection::BotConnectionVersion;

#[derive(Clone, Debug)]
pub struct Connection {
    pub id: Uuid,
    pub plugin: String,
    pub name: String,
    pub credential: String,
    pub settings: Json<JsonObject>,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct BotConnection {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub plugin: String,
    pub settings: Json<JsonObject>,
    pub assigned_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub connection_id: Uuid,
    pub connection_name: String,
    pub connection_credential: String,
    pub connection_settings: Json<JsonObject>,
    pub connection_updated_at: DateTime<Utc>,
}

impl BotConnection {
    pub fn version(&self) -> BotConnectionVersion {
        BotConnectionVersion {
            bot_id: self.bot_id,
            connection_id: self.connection_id,
            id: self.id,
            updated_at: self.updated_at,
            connection_updated_at: self.connection_updated_at,
        }
    }
}
