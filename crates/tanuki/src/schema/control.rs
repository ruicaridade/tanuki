use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::schema::connection::BotConnectionVersion;
use crate::schema::permission::{Decision, PluginGrant, ToolName};
use crate::schema::schema;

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
    match limit {
        Some(limit) if *limit <= Decimal::ZERO => Err(garde::Error::new("must be greater than 0")),
        Some(limit) if limit.scale() > 8 => Err(garde::Error::new("at most 8 decimal places")),
        _ => Ok(()),
    }
}

fn unique(grants: &[PluginGrant], (): &()) -> garde::Result {
    let tools: BTreeSet<_> = grants.iter().map(|grant| (&grant.plugin, &grant.tool)).collect();

    if tools.len() == grants.len() {
        Ok(())
    } else {
        Err(garde::Error::new("Duplicate plugin tool grant"))
    }
}

impl ControlUpdate {
    pub fn grant(&self, plugin: &str, tool: &str) -> Option<&PluginGrant> {
        self.tool_grants
            .iter()
            .find(|grant| &*grant.plugin == plugin && &*grant.tool == tool)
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

        let granted = match plugin {
            None => Decision::Allow,
            Some(plugin) => match self.grant(plugin, tool) {
                Some(grant) if grant.binding.as_ref() == binding => grant.decision,
                _ => Decision::Deny,
            },
        };

        match granted {
            Decision::Allow if self.approval_tools.iter().any(|gated| &**gated == tool) => Decision::Approval,
            decision => decision,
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
pub struct ApprovalUpdate {
    pub approved: bool,
}
