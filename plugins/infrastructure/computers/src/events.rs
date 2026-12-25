use tanuki::events::BotEvent;
use tanuki::prelude::*;

use crate::models::LoginAgent;

#[event("computers.wake.requested", is(BotEvent), starts_workflows = false)]
pub struct WakeRequested {
    pub bot_id: Uuid,
}

#[event("computers.computer.woken", is(BotEvent), starts_workflows = false)]
pub struct ComputerWoken {
    pub bot_id: Uuid,
    pub level: String,
}

#[event("computers.wake.failed", is(BotEvent), trigger_fields(reason), activity)]
pub struct WakeFailed {
    pub bot_id: Uuid,
    pub reason: String,
}

#[event("computers.wake.refused", is(BotEvent), starts_workflows = false)]
pub struct WakeRefused {
    pub bot_id: Uuid,
    pub reason: String,
}

#[event("computers.wake.delayed", is(BotEvent), starts_workflows = false)]
pub struct WakeDelayed {
    pub bot_id: Uuid,
}

#[event("computers.sleep.requested", is(BotEvent), starts_workflows = false)]
pub struct SleepRequested {
    pub bot_id: Uuid,
}

#[event("computers.computer.slept", is(BotEvent), starts_workflows = false)]
pub struct ComputerSlept {
    pub bot_id: Uuid,
    pub erased: bool,
}

#[event("computers.computer.lost", is(BotEvent), trigger_fields(reason), activity)]
pub struct ComputerLost {
    pub bot_id: Uuid,
    pub reason: String,
}

#[event("computers.room.requested", starts_workflows = false)]
pub struct RoomRequested {
    pub bot_id: Uuid,
}

#[event("computers.disk.filled", is(BotEvent), activity)]
pub struct DiskFilled {
    pub bot_id: Uuid,
    pub used: u64,
    pub size: u64,
}

#[event("computers.computer.restarted", is(BotEvent), trigger_fields(erased), activity)]
pub struct ComputerRestarted {
    pub bot_id: Uuid,
    pub user_id: Uuid,
    pub erased: bool,
}

#[event("computers.login.requested", is(BotEvent), starts_workflows = false)]
pub struct LoginRequested {
    pub bot_id: Uuid,
    pub user_id: Uuid,
}

#[event("computers.login.changed", is(BotEvent), trigger_fields(agent, signed_in), activity)]
pub struct LoginChanged {
    pub bot_id: Uuid,
    pub user_id: Uuid,
    pub agent: LoginAgent,
    pub signed_in: bool,
}
