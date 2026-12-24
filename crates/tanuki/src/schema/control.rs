use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::schema::connection::BotConnectionVersion;
use crate::schema::permission::{Decision, PluginGrant, ToolName};
use crate::schema::schema;
use crate::stored_by_name;
use crate::tool::CORE;

#[schema]
#[derive(Default)]
pub struct ControlUpdate {
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    #[garde(custom(positive))]
    pub hourly_usd: Option<Decimal>,
    #[serde(default)]
    #[garde(custom(positive))]
    pub daily_usd: Option<Decimal>,
    #[serde(default)]
    #[garde(inner(range(min = 1)))]
    pub hourly_requests: Option<i32>,
    #[serde(default)]
    #[garde(inner(range(min = 1)))]
    pub daily_requests: Option<i32>,
    #[serde(default)]
    #[garde(length(max = 500), custom(unique), dive)]
    pub tool_grants: Vec<PluginGrant>,
    #[serde(default)]
    #[garde(length(max = 500))]
    pub denied_tools: Vec<ToolName>,
    #[serde(default)]
    #[garde(length(max = 100))]
    pub approval_tools: Vec<ToolName>,
}

fn positive(limit: &Option<Decimal>, (): &()) -> garde::Result {
    limit.as_ref().map_or(Ok(()), |limit| amount(limit, &()))
}

fn amount(limit: &Decimal, (): &()) -> garde::Result {
    match limit {
        limit if *limit <= Decimal::ZERO => Err(garde::Error::new("must be greater than 0")),
        limit if limit.scale() > 8 => Err(garde::Error::new("at most 8 decimal places")),
        _ => Ok(()),
    }
}

fn unique(grants: &[PluginGrant], (): &()) -> garde::Result {
    let tools: BTreeSet<_> = grants.iter().map(|grant| (&grant.plugin, &grant.tool)).collect();

    if tools.len() == grants.len() { Ok(()) } else { Err(garde::Error::new("Duplicate plugin tool grant")) }
}

impl ControlUpdate {
    pub fn grant(&self, plugin: &str, tool: &str) -> Option<&PluginGrant> {
        self.tool_grants.iter().find(|grant| &*grant.plugin == plugin && &*grant.tool == tool)
    }

    pub fn decision(
        &self,
        plugin: Option<&str>,
        tool: &str,
        binding: Option<&BotConnectionVersion>,
    ) -> Decision {
        if self.denied_tools.iter().any(|denied| &**denied == tool) {
            return Decision::Deny;
        }

        let granted = match self.grant(plugin.unwrap_or(CORE), tool) {
            Some(grant) if grant.binding.as_ref() == binding => grant.decision,
            _ if plugin.is_none() => Decision::Allow,
            _ => Decision::Deny,
        };

        match granted {
            Decision::Allow if self.approval_tools.iter().any(|gated| &**gated == tool) => Decision::Approval,
            decision => decision,
        }
    }
}

#[schema]
pub struct TaskLimits {
    #[garde(range(min = 1, max = 200))]
    pub per_request: u16,
    #[garde(range(min = 1, max = 50))]
    pub at_once: u16,
    #[garde(custom(amount))]
    pub budget_usd: Decimal,
    pub allow_changes: bool,
    #[serde(default)]
    pub require_checks: bool,
}

impl Default for TaskLimits {
    fn default() -> Self {
        Self {
            per_request: 20,
            at_once: 5,
            budget_usd: Decimal::from(5),
            allow_changes: false,
            require_checks: false,
        }
    }
}

#[schema]
pub struct ApprovalDetail {
    pub id: Uuid,
    pub request_id: Uuid,
    pub tool: String,
    pub arguments: String,
    pub expires_at: DateTime<Utc>,
    pub approved: Option<bool>,
}

#[schema]
pub struct WaitingApproval {
    pub bot: String,
    pub bot_display_name: String,
    pub request_id: Uuid,
    #[schemars(description = "What to decide, or nothing when someone else has to")]
    pub approval: Option<ApprovalDetail>,
}

#[schema]
pub enum TaskStatus {
    Queued,
    Running,
    Waiting,
    Completed,
    Failed,
    Skipped,
    Stopped,
}

stored_by_name!(TaskStatus);

#[schema]
pub struct ApprovalUpdate {
    pub approved: bool,
}
