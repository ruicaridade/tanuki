use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::schema::connection::BotConnectionVersion;
use crate::schema::permission::{ArgumentRule, Decision, PluginGrant, ToolName, ToolPermission};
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

pub(crate) fn positive(limit: &Option<Decimal>, (): &()) -> garde::Result {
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

    pub fn decision(&self, plugin: &str, tool: &str, binding: Option<&BotConnectionVersion>) -> Decision {
        self.decision_or(Decision::Deny, plugin, tool, binding)
    }

    fn decision_or(
        &self,
        undecided: Decision,
        plugin: &str,
        tool: &str,
        binding: Option<&BotConnectionVersion>,
    ) -> Decision {
        if self.denied_tools.iter().any(|denied| &**denied == tool) {
            return Decision::Deny;
        }

        let granted = match self.grant(plugin, tool) {
            Some(grant) if grant.binding.as_ref() == binding => grant.decision,
            _ => undecided,
        };

        match granted {
            Decision::Allow if self.approval_tools.iter().any(|gated| &**gated == tool) => Decision::Approval,
            decision => decision,
        }
    }

    pub fn limits(&self, plugin: &str, permission: &ToolPermission) -> impl Iterator<Item = &ArgumentRule> {
        let group = permission.group.as_ref().and_then(|group| self.grant(plugin, &group.name));
        let grants = self.grant(plugin, &permission.name).into_iter().chain(group);
        grants.flat_map(|grant| &grant.constraints)
    }

    pub fn decide(
        &self,
        plugin: Option<&str>,
        permission: &ToolPermission,
        binding: Option<&BotConnectionVersion>,
    ) -> Decision {
        let tool = &permission.name;
        let undecided = if plugin.is_none() { permission.default } else { Decision::Deny };
        let plugin = plugin.unwrap_or(CORE);
        let own = self.decision_or(undecided, plugin, tool, binding);
        let Some(group) = &permission.group else {
            return own;
        };

        if self.denied_tools.contains(tool) || self.grant(plugin, tool).is_some() {
            return own;
        }

        let asks = if self.approval_tools.contains(tool) { Decision::Approval } else { Decision::Allow };
        self.decision(plugin, &group.name, binding).max(group.at_most).max(asks)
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
    #[serde(default)]
    #[schemars(description = "Whether an owner can allow the tool from now on instead of this once")]
    pub may_allow: bool,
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
    #[serde(default)]
    #[schemars(description = "Also allow the tool from now on, which takes an owner")]
    pub always: bool,
}
