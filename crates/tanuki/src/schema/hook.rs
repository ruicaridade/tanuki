use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::schema::schema;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookRun {
    pub hook: String,
    pub queue: String,
    pub partition: Option<String>,
    pub priority: Option<u32>,
}

#[schema]
pub struct ArchivedEvent {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub kind: String,
    pub key: String,
    pub occurred_at: DateTime<Utc>,
    pub causation_id: Option<Uuid>,
    pub correlation_id: Uuid,
    pub hops: i32,
    pub payload: String,
}
