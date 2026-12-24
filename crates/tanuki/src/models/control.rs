use rust_decimal::Decimal;
use sqlx::types::Json;
use uuid::Uuid;

use crate::protocol::TurnActivity;
use crate::schema::control::{ControlUpdate, TaskLimits, TaskStatus};
use crate::schema::permission::{PluginGrant, ToolName};

#[derive(Clone, Debug)]
pub struct BotControl {
    pub bot_id: Uuid,
    pub paused: bool,
    pub hourly_usd: Option<Decimal>,
    pub daily_usd: Option<Decimal>,
    pub hourly_requests: Option<i32>,
    pub daily_requests: Option<i32>,
    pub approval_tools: Vec<String>,
    pub tool_grants: Json<Vec<PluginGrant>>,
    pub denied_tools: Vec<String>,
    pub task_limits: Option<Json<TaskLimits>>,
}

impl BotControl {
    pub fn spending_limited(&self) -> bool {
        self.hourly_usd.is_some() || self.daily_usd.is_some()
    }

    pub fn limited(&self) -> bool {
        self.spending_limited() || self.hourly_requests.is_some() || self.daily_requests.is_some()
    }

    pub fn tasks(&self) -> TaskLimits {
        self.task_limits.as_ref().map(|limits| limits.0.clone()).unwrap_or_default()
    }

    pub fn policy(&self) -> ControlUpdate {
        ControlUpdate {
            paused: self.paused,
            hourly_usd: self.hourly_usd,
            daily_usd: self.daily_usd,
            hourly_requests: self.hourly_requests,
            daily_requests: self.daily_requests,
            tool_grants: self.tool_grants.0.clone(),
            denied_tools: names(&self.denied_tools),
            approval_tools: names(&self.approval_tools),
        }
    }
}

fn names(tools: &[String]) -> Vec<ToolName> {
    tools.iter().filter_map(|tool| tool.parse().ok()).collect()
}

pub struct ExpertTask {
    pub id: Uuid,
    pub request_id: Uuid,
    pub bot: String,
    pub bot_display_name: String,
    pub bot_description: String,
    pub text: String,
    pub status: TaskStatus,
    pub result: Option<String>,
    pub awaiting_approval: bool,
    pub activity: Option<Json<TurnActivity>>,
}
