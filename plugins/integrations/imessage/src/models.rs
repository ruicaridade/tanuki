use chrono::{DateTime, Utc};
use tanuki::prelude::*;

pub struct ConnectedBot {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub project_id: Option<String>,
    pub destination_id: Option<String>,
    pub secret_sealed: Option<String>,
    pub problem: Option<String>,
}

pub struct Account {
    pub handle: String,
    pub user_id: Uuid,
    pub linked_at: DateTime<Utc>,
}
