use chrono::{DateTime, Utc};
use sqlx::types::Json;
use uuid::Uuid;

use crate::schema::avatar::BotAvatar;
use crate::schema::bot::{BotConfig, BotDetail, BotListItem};

#[derive(Clone, Debug)]
pub struct Bot {
    pub id: Uuid,
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub soul: String,
    pub model_id: Option<String>,
    pub tools: Json<Vec<String>>,
    pub config: Json<BotConfig>,
    pub avatar: Json<BotAvatar>,
    pub open_to_everyone: bool,
    pub can_join_teams: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Bot {
    pub fn detail(&self) -> BotDetail {
        BotDetail {
            name: self.name.clone(),
            display_name: self.display_name.clone(),
            description: self.description.clone(),
            soul: self.soul.clone(),
            model_id: self.model_id.clone(),
            tools: self.tools.0.clone(),
            config: self.config.0.clone(),
            avatar: self.avatar.0.clone(),
            open_to_everyone: self.open_to_everyone,
            can_join_teams: self.can_join_teams,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }

    pub fn list_item(&self) -> BotListItem {
        BotListItem {
            name: self.name.clone(),
            display_name: self.display_name.clone(),
            description: self.description.clone(),
            model_id: self.model_id.clone(),
            tools: self.tools.0.clone(),
            config: self.config.0.clone(),
            avatar: self.avatar.0.clone(),
            open_to_everyone: self.open_to_everyone,
            can_join_teams: self.can_join_teams,
        }
    }
}
