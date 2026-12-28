use chrono::{DateTime, Utc};

pub struct TurnScope {
    pub bot_ids: Vec<String>,
    pub editable: Vec<String>,
    pub automation_sources: Vec<String>,
    pub since: Option<DateTime<Utc>>,
}
