use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use tanuki::prelude::*;
use tanuki::schema::JsonObject;
use tanuki::schema::subscription::SubscriptionFilter;

#[derive(Clone, Debug)]
pub struct Watcher {
    pub subscription_id: Uuid,
    pub bot_id: Uuid,
    pub event_type: String,
    pub filter: Json<SubscriptionFilter>,
    pub created_at: DateTime<Utc>,
    pub bot_settings: Json<JsonObject>,
    pub assigned_at: DateTime<Utc>,
}

pub struct Snapshot {
    pub target_id: String,
    pub checked_at: DateTime<Utc>,
    pub subscription_ids: Vec<Uuid>,
    pub files: Json<FileStates>,
}

pub type FileStates = BTreeMap<String, FileState>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileState {
    pub parent: Option<String>,
    pub name_hash: String,
    pub modified: Option<DateTime<Utc>>,
}
