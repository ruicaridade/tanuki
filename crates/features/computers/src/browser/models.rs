use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::stored_by_name;

#[derive(Clone, Copy)]
pub struct Viewer {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub user_id: Uuid,
}

pub struct Control {
    pub viewer_id: Uuid,
    pub returned: bool,
}

#[schema]
pub enum HelpState {
    Waiting,
    HandedBack,
    Left,
    Expired,
}

stored_by_name!(HelpState);

pub struct HelpRequest {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub turn_id: Uuid,
    pub workflow_id: String,
    pub reason: String,
    pub state: HelpState,
    pub created_at: DateTime<Utc>,
}
