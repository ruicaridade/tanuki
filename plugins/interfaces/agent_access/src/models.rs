use chrono::{DateTime, Utc};
use tanuki::prelude::*;

use crate::schema::AgentTokenListItem;

pub struct AgentToken {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

impl AgentToken {
    pub fn list_item(self) -> AgentTokenListItem {
        AgentTokenListItem {
            id: self.id,
            name: self.name,
            created_at: self.created_at,
            expires_at: self.expires_at,
        }
    }
}
