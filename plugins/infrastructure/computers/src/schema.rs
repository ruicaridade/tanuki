use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::protocol::ComputerIsolation;

use crate::isolation::IsolationLevel;
use crate::models::ComputerState;

#[schema]
pub struct ComputerDetail {
    pub state: ComputerState,
    pub changed_at: Option<DateTime<Utc>>,
    pub level: Option<IsolationLevel>,
    pub weak: bool,
    pub refusal: Option<String>,
    pub problem: Option<String>,
    pub disk_used: Option<i64>,
    pub disk_size: Option<i64>,
    pub disk_full: bool,
    pub background: i32,
    pub idle_seconds: u32,
    pub browser: bool,
    pub can_edit: bool,
}

#[schema]
pub struct ComputerListItem {
    pub bot: String,
    pub display_name: String,
    pub state: ComputerState,
    pub level: Option<IsolationLevel>,
    pub disk_used: Option<i64>,
    pub disk_size: Option<i64>,
    pub background: i32,
    pub problem: Option<String>,
}

#[schema]
pub struct RefusedBot {
    pub bot: String,
    pub display_name: String,
    pub needs: ComputerIsolation,
}

#[schema]
pub struct FleetDetail {
    pub levels: Vec<IsolationLevel>,
    pub weak: bool,
    pub problem: Option<String>,
    pub awake: i64,
    pub waiting: i64,
    pub awake_limit: u32,
    pub computers: Vec<ComputerListItem>,
    pub refused: Vec<RefusedBot>,
}
