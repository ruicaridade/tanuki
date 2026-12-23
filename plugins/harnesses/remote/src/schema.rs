use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::protocol::Placement;

#[schema]
#[derive(Default)]
pub enum WorkerState {
    #[default]
    Ready,
    Draining,
    Revoked,
}

#[schema]
pub struct WorkerUpdate {
    pub state: WorkerState,
}

#[schema]
pub struct WorkerDetail {
    pub worker: Uuid,
    pub models: BTreeSet<String>,
    pub placement: Placement,
    pub seen: DateTime<Utc>,
    pub online: bool,
    pub execution: Option<Uuid>,
    pub state: WorkerState,
}
