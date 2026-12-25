use chrono::{DateTime, Utc};
use sqlx::types::Json;
use tanuki::prelude::*;
use tanuki::protocol::IsolationPolicy;
use tanuki::stored_by_name;

use crate::isolation::IsolationLevel;

#[schema]
pub enum ComputerState {
    Asleep,
    Waiting,
    Starting,
    Awake,
    Stopping,
}

#[schema]
pub enum LoginAgent {
    Claude,
    Codex,
}

stored_by_name!(ComputerState, LoginAgent);

#[derive(Clone)]
pub struct Computer {
    pub bot_id: Uuid,
    pub state: ComputerState,
    pub changed_at: DateTime<Utc>,
    pub used_at: Option<DateTime<Utc>>,
    pub seen_at: Option<DateTime<Utc>>,
    pub last_turn_id: Option<Uuid>,
    pub policy: Json<IsolationPolicy>,
    pub level: Option<IsolationLevel>,
    pub image: Option<String>,
    pub address: Option<String>,
    pub token: Option<String>,
    pub certificate: Option<String>,
    pub problem: Option<String>,
    pub failed_at: Option<DateTime<Utc>>,
    pub erasing: bool,
    pub disk_used: Option<i64>,
    pub disk_size: Option<i64>,
    pub background: i32,
    pub has_agents: bool,
    pub updated_at: Option<DateTime<Utc>>,
}

impl Computer {
    pub fn name(bot_id: Uuid) -> String {
        format!("bot-{}", bot_id.simple())
    }

    pub fn meets(&self, wanted: &IsolationPolicy) -> bool {
        self.level.is_some_and(|level| level.satisfies(wanted.computer))
            && self.policy.network == wanted.network
    }

    pub fn is_full(&self) -> bool {
        matches!((self.disk_used, self.disk_size), (Some(used), Some(size)) if size > 0 && used >= size / 100 * 97)
    }
}

pub struct Login {
    pub agent: LoginAgent,
    pub credential: Option<String>,
    pub job_id: Option<Uuid>,
    pub changed_at: DateTime<Utc>,
}
