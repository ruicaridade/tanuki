use chrono::{DateTime, Utc};
use uuid::Uuid;

const ACTOR_PREFIX: &str = "user-";

#[derive(Clone, Debug, PartialEq)]
pub struct User {
    pub id: Uuid,
    pub email: String,
    pub created_at: DateTime<Utc>,
}

impl User {
    pub fn actor_id(&self) -> String {
        Self::actor_for(self.id)
    }

    pub fn actor_for(user_id: Uuid) -> String {
        format!("{ACTOR_PREFIX}{}", user_id.simple())
    }
}
