use std::collections::HashMap;

use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::schema::control::ControlUpdate;
use tanuki::schema::permission::{Decision, PermissionDetail, PermissionUpdate, PluginGrant};
use tanuki::schema::validate;

use crate::models::Approval;
use crate::queries::{connection as connections, control as queries};

#[derive(Debug, thiserror::Error, Failure)]
pub enum ControlError {
    #[error("{0}")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "PermissionUnavailableError")]
    Permission(&'static str),
    #[error("This approval is not pending")]
    #[failure(status = CONFLICT, name = "ApprovalUnavailableError")]
    Approval,
}

const UNAVAILABLE: ControlError = ControlError::Permission("This tool or permission is unavailable");
const GRANTS_ELSEWHERE: ControlError =
    ControlError::Permission("Use the bot permissions endpoint to change plugin grants");
const TOO_MANY: ControlError = ControlError::Permission("Too many tool overrides");

#[derive(Service)]
pub struct ControlService {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
}

impl ControlService {
    pub async fn read(&self, bot: &Bot) -> Result<ControlUpdate> {
        let held = queries::find_control(&self.db, bot.id).await?;
        Ok(held.map(|control| control.policy()).unwrap_or_default())
    }

    pub async fn change(
        &self,
        bot: &Bot,
        user: &User,
        policy: ControlUpdate,
        grants_sent: bool,
    ) -> Result<ControlUpdate> {
        let held = queries::get_control_for_update(&self.db, bot.id).await?.policy();

        if grants_sent && policy.tool_grants != held.tool_grants {
            return Err(GRANTS_ELSEWHERE.into());
        }

        let policy = ControlUpdate { tool_grants: held.tool_grants, ..policy };
        self.save(bot, user, &policy).await?;
        Ok(policy)
    }

    pub async fn permissions(&self, bot: &Bot) -> Result<Vec<PermissionDetail>> {
        let registry = &self.context.registry;
        let assigned = connections::list_bot_connections(&self.db, bot.id).await?;
        let connected: HashMap<_, _> =
            assigned.iter().map(|found| (found.plugin.as_str(), found.version())).collect();
        let policy = self.read(bot).await?;

        let reachable = registry.permissions().filter(|(plugin, _)| {
            registry.integration(plugin).is_none() || connected.contains_key(plugin.as_str())
        });
        let detail = |(plugin, permission): &(String, ToolPermission)| {
            let grant = policy.grant(plugin, &permission.name);

            PermissionDetail {
                permission: permission.clone(),
                plugin: plugin.clone(),
                decision: policy.decision(Some(plugin), &permission.name, connected.get(plugin.as_str())),
                bot_constraints: grant.map(|grant| grant.constraints.clone()).unwrap_or_default(),
            }
        };
        Ok(reachable.map(detail).collect())
    }

    pub async fn change_permission(
        &self,
        bot: &Bot,
        user: &User,
        tool: &str,
        change: PermissionUpdate,
    ) -> Result {
        let registry = &self.context.registry;
        let (plugin, permission) = registry.permission(tool).ok_or(UNAVAILABLE)?;
        let binding = if registry.integration(plugin).is_some() {
            let assigned = connections::find_bot_connection(&self.db, bot.id, plugin).await?;
            Some(assigned.ok_or(UNAVAILABLE)?.version())
        } else {
            None
        };

        let mut policy = queries::get_control_for_update(&self.db, bot.id).await?.policy();
        let previous = policy.grant(plugin, tool).map(|grant| grant.constraints.clone());
        let grant = PluginGrant {
            binding,
            plugin: plugin.parse().map_err(|_| UNAVAILABLE)?,
            tool: permission.name.clone(),
            decision: change.decision,
            constraints: change.constraints.or(previous).unwrap_or_default(),
        };

        policy.tool_grants.retain(|held| *held.plugin != **plugin || *held.tool != *tool);
        policy.tool_grants.push(grant);
        policy.denied_tools.retain(|name| **name != *tool);
        policy.approval_tools.retain(|name| **name != *tool);
        validate(&policy).map_err(|_| TOO_MANY)?;

        self.save(bot, user, &policy).await
    }

    pub async fn list_approvals(&self, bot: &Bot) -> Result<Vec<Approval>> {
        queries::list_pending_approvals(&self.db, bot.id, utc_now()).await
    }

    pub async fn decide(
        &self,
        bot: &Bot,
        user: &User,
        approval_id: Uuid,
        approved: bool,
    ) -> Result<Approval> {
        let decided =
            queries::update_pending_approval(&self.db, bot.id, approval_id, user.id, approved, utc_now())
                .await?
                .ok_or(ControlError::Approval)?;

        let event = ApprovalDecided {
            bot_id: bot.id,
            approval_id,
            user_id: user.id,
            approved,
            workflow_id: decided.workflow_id.clone(),
        };
        let key = ApprovalRequested::key_for(approval_id);

        match self.events.log().find(&self.db, &key).await? {
            Some(requested) => self.events.emit(event.caused_by(&requested.envelope)).await?,
            None => self.events.emit(event).await?,
        };

        Ok(decided)
    }

    async fn save(&self, bot: &Bot, user: &User, policy: &ControlUpdate) -> Result {
        queries::update_control(&self.db, bot.id, policy).await?;
        let updated = ControlUpdated { bot_id: bot.id, user_id: user.id, policy: policy.clone() };
        self.events.emit(updated).await?;

        for pending in self.list_approvals(bot).await? {
            if refuses(policy, &pending.tool) {
                self.decide(bot, user, pending.id, false).await?;
            }
        }

        Ok(())
    }
}

fn refuses(policy: &ControlUpdate, tool: &str) -> bool {
    policy.paused
        || policy.denied_tools.iter().any(|denied| **denied == *tool)
        || policy.tool_grants.iter().any(|grant| *grant.tool == *tool && grant.decision == Decision::Deny)
}
