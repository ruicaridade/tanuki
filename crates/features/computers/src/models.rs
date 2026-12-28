use chrono::{DateTime, Utc};
use sqlx::types::Json;
use tanuki::prelude::*;
use tanuki::protocol::{IsolationOffer, IsolationPolicy, MachineName};
use tanuki::stored_by_name;

#[schema]
pub enum ComputerState {
    Asleep,
    Waiting,
    Starting,
    Awake,
    Stopping,
}

stored_by_name!(ComputerState);

#[derive(Clone)]
pub struct Computer {
    pub bot_id: Uuid,
    pub state: ComputerState,
    pub changed_at: DateTime<Utc>,
    pub used_at: Option<DateTime<Utc>>,
    pub seen_at: Option<DateTime<Utc>>,
    pub last_turn_id: Option<Uuid>,
    pub policy: Json<IsolationPolicy>,
    pub isolation: Option<Json<IsolationOffer>>,
    pub revision: Option<String>,
    pub token: Option<String>,
    pub certificate: Option<String>,
    pub problem: Option<String>,
    pub failed_at: Option<DateTime<Utc>>,
    pub erasing: bool,
    pub disk_used: Option<i64>,
    pub disk_size: Option<i64>,
    pub background: i32,
}

impl Computer {
    pub fn name(bot_id: Uuid) -> MachineName {
        MachineName::unique("bot", bot_id)
    }

    pub fn meets(&self, wanted: &IsolationPolicy) -> bool {
        self.isolation.as_ref().is_some_and(|isolation| isolation.level.satisfies(wanted.computer))
            && self.policy.network == wanted.network
    }

    pub fn is_full(&self) -> bool {
        matches!((self.disk_used, self.disk_size), (Some(used), Some(size)) if size > 0 && used >= size / 100 * 97)
    }
}
