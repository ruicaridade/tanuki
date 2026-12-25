use uuid::Uuid;

use crate::event::{Event, event};
use crate::events::{BotEvent, WaitEnded};
use crate::schema::control::{ControlUpdate, TaskLimits};

#[event("bot.control.updated", is(BotEvent))]
pub struct ControlUpdated {
    pub bot_id: Uuid,
    pub user_id: Uuid,
    pub policy: ControlUpdate,
}

#[event("bot.task_limits.updated", is(BotEvent))]
pub struct TaskLimitsUpdated {
    pub bot_id: Uuid,
    pub user_id: Uuid,
    pub limits: TaskLimits,
}

#[event("bot.operation.blocked", is(BotEvent))]
pub struct OperationBlocked {
    pub bot_id: Uuid,
    pub hook: String,
}

#[event("bot.approval.requested", is(BotEvent))]
pub struct ApprovalRequested {
    pub bot_id: Uuid,
    pub approval_id: Uuid,
    pub tool: String,
    #[serde(default)]
    pub confirmers: Vec<Uuid>,
}

impl ApprovalRequested {
    pub fn key_for(approval_id: Uuid) -> String {
        format!("{}:{approval_id}", Self::NAME)
    }
}

#[event("bot.approval.decided", is(BotEvent, WaitEnded))]
pub struct ApprovalDecided {
    pub bot_id: Uuid,
    pub approval_id: Uuid,
    pub user_id: Uuid,
    pub approved: bool,
    pub workflow_id: String,
}

impl WaitEnded for ApprovalDecided {
    fn workflow_id(&self) -> &str {
        &self.workflow_id
    }

    fn topic(&self) -> String {
        self.approval_id.to_string()
    }
}

#[event("runtime.worker.updated")]
pub struct WorkerUpdated {
    pub worker: Uuid,
    #[serde(default)]
    pub runtime: Option<String>,
    pub user_id: Uuid,
    pub state: String,
}
