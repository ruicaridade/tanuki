use std::collections::{BTreeMap, HashMap};

use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::schema::control::{ApprovalDetail, ApprovalUpdate, ControlUpdate, TaskLimits, WaitingApproval};
use tanuki::schema::permission::{
    Decision, PermissionDetail, PermissionUpdate, PermissionsPatch, PluginGrant, ToolName,
};
use tanuki::schema::validate;
use tanuki::services::{Access, Approvals, Bots};
use tanuki::tool::CORE;

use crate::models::Approval;
use crate::queries::{connection as connections, control as queries, event as records};
use crate::tools;

#[derive(Debug, thiserror::Error, Failure)]
pub enum ControlError {
    #[error("{0}")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "PermissionUnavailableError")]
    Permission(&'static str),
    #[error("This approval is not pending")]
    #[failure(status = CONFLICT, name = "ApprovalUnavailableError")]
    Approval,
}

const DECIDABLE: i64 = 100;
const UNAVAILABLE: ControlError = ControlError::Permission("This tool or permission is unavailable");
const GRANTS_ELSEWHERE: ControlError =
    ControlError::Permission("Use the bot permissions endpoint to change plugin grants");
const TOO_MANY: ControlError = ControlError::Permission("Too many tool overrides");

#[derive(Service)]
#[service(dyn Approvals)]
pub struct ControlService {
    db: Db,
    scope: Scope,
    events: EventSink,
    access: Dep<dyn Access>,
    bots: Dep<dyn Bots>,
    context: Dep<Context>,
}

#[async_trait]
impl Approvals for ControlService {
    async fn list_pending(&self, bot: &Bot, user: &User) -> Result<Vec<ApprovalDetail>> {
        Ok(self.list_approvals(bot, user).await?.into_iter().map(Approval::detail).collect())
    }

    async fn list_waiting(&self, origin_event_id: Uuid, user: &User) -> Result<Vec<WaitingApproval>> {
        let mut waiting = Vec::new();

        for pending in queries::list_waiting_approvals(&self.db, origin_event_id, utc_now()).await? {
            let Some(bot) = self.bots.find(pending.bot_id).await? else {
                continue;
            };
            let decides = self.may_decide(&bot, user, &pending).await?;

            waiting.push(WaitingApproval {
                bot: bot.name,
                bot_display_name: bot.display_name,
                request_id: pending.request_id,
                approval: decides.then(|| pending.detail()),
            });
        }

        Ok(waiting)
    }

    async fn decide(
        &self,
        bot: &Bot,
        user: &User,
        approval_id: Uuid,
        approved: bool,
    ) -> Result<ApprovalDetail> {
        let decision = ApprovalUpdate { approved, always: false };
        Ok(self.decide_pending(bot, user, approval_id, &decision).await?.detail())
    }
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

    pub async fn read_task_limits(&self, bot: &Bot) -> Result<TaskLimits> {
        let held = queries::find_control(&self.db, bot.id).await?;
        Ok(held.map(|control| control.tasks()).unwrap_or_default())
    }

    pub async fn change_task_limits(&self, bot: &Bot, user: &User, limits: TaskLimits) -> Result<TaskLimits> {
        queries::create_control(&self.db, bot.id).await?;
        queries::update_task_limits(&self.db, bot.id, &limits).await?;
        let updated = TaskLimitsUpdated { bot_id: bot.id, user_id: user.id, limits: limits.clone() };
        self.events.emit(updated).await?;
        Ok(limits)
    }

    pub async fn permissions(&self, bot: &Bot) -> Result<Vec<PermissionDetail>> {
        let registry = &self.context.registry;
        let assigned = connections::list_bot_connections(&self.db, bot.id).await?;
        let connected: HashMap<_, _> =
            assigned.iter().map(|found| (found.plugin.as_str(), found.version())).collect();
        let policy = self.read(bot).await?;
        let suggested = queries::find_suggested_tools(&self.db, bot.id).await?;

        let detail = |plugin: Option<&str>, permission: ToolPermission| {
            let binding = plugin.and_then(|plugin| connected.get(plugin));
            let owner = plugin.unwrap_or(CORE);
            let grant = policy.grant(owner, &permission.name);

            PermissionDetail {
                decision: policy.decide(plugin, &permission, binding),
                bot_constraints: grant.map(|grant| grant.constraints.clone()).unwrap_or_default(),
                plugin: owner.to_owned(),
                permission: ToolPermission {
                    default: suggested.get(&permission.name).copied().unwrap_or(permission.default),
                    ..permission
                },
            }
        };

        let core = tools::permissions(&self.scope, bot).await?;
        let named = policy.tool_grants.iter().filter(|grant| registry.declared(&grant.tool).is_none());
        let opened = named.filter_map(|grant| registry.permission(&grant.tool));
        let reachable = registry.permissions().cloned().chain(opened).filter(|(plugin, _)| {
            registry.integration(plugin).is_none() || connected.contains_key(plugin.as_str())
        });
        let offered = reachable.map(|(plugin, permission)| detail(Some(&plugin), permission));
        Ok(core.into_iter().map(|permission| detail(None, permission)).chain(offered).collect())
    }

    pub async fn suggest(&self, bot: &Bot, user: &User, tools: &BTreeMap<ToolName, Decision>) -> Result {
        queries::create_control(&self.db, bot.id).await?;
        queries::update_suggested_tools(&self.db, bot.id, tools).await?;

        let offered = self.permissions(bot).await?.into_iter().map(|offer| offer.permission.name);
        let decisions: BTreeMap<_, _> =
            offered.filter_map(|name| Some((name.clone(), *tools.get(&name)?))).collect();

        if decisions.is_empty() {
            return Ok(());
        }

        self.decide_permissions(bot, user, &PermissionsPatch { decisions }).await
    }

    pub async fn change_permission(
        &self,
        bot: &Bot,
        user: &User,
        tool: &str,
        change: PermissionUpdate,
    ) -> Result {
        self.change_permissions(bot, user, vec![(tool, change)]).await
    }

    pub async fn decide_permissions(&self, bot: &Bot, user: &User, patch: &PermissionsPatch) -> Result {
        let decided = patch.decisions.iter().map(|(tool, decision)| {
            let change = PermissionUpdate { decision: *decision, constraints: None };
            (&**tool, change)
        });

        self.change_permissions(bot, user, decided.collect()).await
    }

    async fn change_permissions(
        &self,
        bot: &Bot,
        user: &User,
        changes: Vec<(&str, PermissionUpdate)>,
    ) -> Result {
        let registry = &self.context.registry;
        let core = tools::permissions(&self.scope, bot).await?;
        let assigned = connections::list_bot_connections(&self.db, bot.id).await?;
        let mut policy = queries::get_control_for_update(&self.db, bot.id).await?.policy();

        for (tool, change) in changes {
            let (plugin, name) = match core.iter().find(|permission| *permission.name == *tool) {
                Some(permission) => (CORE.to_owned(), permission.name.clone()),
                None => {
                    let (plugin, permission) = registry.permission(tool).ok_or(UNAVAILABLE)?;
                    (plugin, permission.name)
                }
            };
            let binding = if registry.integration(&plugin).is_some() {
                let connection = assigned.iter().find(|found| *found.plugin == *plugin);
                Some(connection.ok_or(UNAVAILABLE)?.version())
            } else {
                None
            };
            let previous = policy.grant(&plugin, tool).map(|grant| grant.constraints.clone());
            let grant = PluginGrant {
                binding,
                plugin: plugin.parse().map_err(|_| UNAVAILABLE)?,
                tool: name,
                decision: change.decision,
                constraints: change.constraints.or(previous).unwrap_or_default(),
            };

            policy.tool_grants.retain(|held| *held.plugin != *plugin || *held.tool != *tool);
            policy.tool_grants.push(grant);
            policy.denied_tools.retain(|name| **name != *tool);
            policy.approval_tools.retain(|name| **name != *tool);
        }

        validate(&policy).map_err(|_| TOO_MANY)?;
        self.save(bot, user, &policy).await
    }

    pub async fn clear_permission(&self, bot: &Bot, user: &User, tool: &str) -> Result {
        let mut policy = queries::get_control_for_update(&self.db, bot.id).await?.policy();
        let held = policy.tool_grants.len();
        policy.tool_grants.retain(|grant| *grant.tool != *tool);

        if policy.tool_grants.len() == held {
            return Ok(());
        }

        self.save(bot, user, &policy).await
    }

    async fn may_decide(&self, bot: &Bot, user: &User, approval: &Approval) -> Result<bool> {
        Ok(match self.access.level(bot, Some(user.id)).await? {
            Some(BotAccessLevel::Owner) => true,
            Some(_) => approval.may_be_confirmed_by(user.id),
            None => false,
        })
    }

    pub async fn list_decidable(&self, user: &User) -> Result<Vec<WaitingApproval>> {
        let bots = self.bots.list().await?;
        let levels = self.access.levels(&bots, Some(user.id)).await?;
        let usable: Vec<_> = levels.keys().copied().collect();
        let owned = levels.iter().filter(|(_, level)| **level == BotAccessLevel::Owner);
        let owned: Vec<_> = owned.map(|(bot_id, _)| *bot_id).collect();
        let bots: HashMap<_, _> = bots.iter().map(|bot| (bot.id, bot)).collect();
        let pending =
            queries::list_decidable_approvals(&self.db, user.id, &owned, &usable, utc_now(), DECIDABLE);

        let described = pending.await?.into_iter().filter_map(|pending| {
            let bot = bots.get(&pending.bot_id)?;

            Some(WaitingApproval {
                bot: bot.name.clone(),
                bot_display_name: bot.display_name.clone(),
                request_id: pending.request_id,
                approval: Some(pending.detail()),
            })
        });
        Ok(described.collect())
    }

    pub async fn list_approvals(&self, bot: &Bot, user: &User) -> Result<Vec<Approval>> {
        let mut pending = queries::list_pending_approvals(&self.db, bot.id, utc_now()).await?;

        if !self.access.allows(bot, Some(user.id), BotAccessLevel::Owner).await? {
            pending.retain(|approval| approval.may_be_confirmed_by(user.id));
        }

        Ok(pending)
    }

    pub async fn decide_pending(
        &self,
        bot: &Bot,
        user: &User,
        approval_id: Uuid,
        decision: &ApprovalUpdate,
    ) -> Result<Approval> {
        let mut pending = self.list_approvals(bot, user).await?.into_iter();
        let approval = pending.find(|pending| pending.id == approval_id).ok_or(ControlError::Approval)?;
        let decided = self.settle(bot.id, user, approval_id, decision.approved).await?;

        if decision.approved && decision.always {
            self.access.require(bot, Some(user.id), BotAccessLevel::Owner).await?;
            let allowed = PermissionUpdate { decision: Decision::Allow, constraints: None };
            self.change_permission(bot, user, &approval.tool, allowed).await?;
        }

        Ok(decided)
    }

    pub async fn stop_turn(&self, user: Option<&User>, request: &On<BotTurnRequested>) -> Result {
        records::find_event_for_update(&self.db, request.id()).await?;

        if self.events.exists_caused(request.id(), &TURN_OUTCOMES).await? {
            return Ok(());
        }

        let stopped = request.skipped(TurnSkipReason::Stopped);
        self.events.emit(stopped.caused_by(request.envelope())).await?;

        match user {
            Some(user) => self.refuse_waiting(request.turn.bot_id, user, request.id()).await,
            None => Ok(()),
        }
    }

    async fn refuse_waiting(&self, bot_id: Uuid, user: &User, request_id: Uuid) -> Result {
        for pending in queries::list_pending_approvals(&self.db, bot_id, utc_now()).await? {
            if pending.request_id == request_id {
                self.settle(bot_id, user, pending.id, false).await?;
            }
        }

        Ok(())
    }

    async fn settle(&self, bot_id: Uuid, user: &User, approval_id: Uuid, approved: bool) -> Result<Approval> {
        let decided =
            queries::update_pending_approval(&self.db, bot_id, approval_id, user.id, approved, utc_now())
                .await?
                .ok_or(ControlError::Approval)?;

        let event = ApprovalDecided {
            bot_id,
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

        for pending in queries::list_pending_approvals(&self.db, bot.id, utc_now()).await? {
            if refuses(policy, &pending.tool) {
                self.settle(bot.id, user, pending.id, false).await?;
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
