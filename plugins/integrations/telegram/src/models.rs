use chrono::{DateTime, Utc};
use tanuki::prelude::*;

pub struct ConnectedBot {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub telegram_id: Option<i64>,
    pub username: Option<String>,
    pub problem: Option<String>,
}

pub struct Account {
    pub telegram_id: i64,
    pub user_id: Uuid,
    pub name: String,
    pub linked_at: DateTime<Utc>,
}
