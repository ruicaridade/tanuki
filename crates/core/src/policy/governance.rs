use async_trait::async_trait;
use serde_json::Value;
use tanuki::Result;
use tanuki::clock::utc_now;
use tanuki::db::Db;
use tanuki::event::Occurrence;
use tanuki::queries::connection::find_bot_connection;
use tanuki::queries::control::find_control;
use tanuki::schema::JsonObject;
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::control::ControlUpdate;
use tanuki::schema::permission::{Decision, EnforcedValue, ToolPermission};
use tanuki::schema::subscription::{ConditionValue, SubscriptionOperator};
use tanuki::scope::Service;
use tanuki::services::{Deliveries, DeliveryCheck};
use tanuki::turn::{ControlStopped, ResourceRule, SubscriptionRule, ToolRequirements};
use uuid::Uuid;

use crate::queries::subscription::list_active_subscriptions;

pub struct ToolUse<'a> {
    pub bot_id: Uuid,
    pub plugin: Option<&'a str>,
    pub binding: Option<&'a BotConnectionVersion>,
    pub permission: &'a ToolPermission,
    pub requirements: &'a ToolRequirements,
    pub origin: Option<&'a Occurrence>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Allowed(JsonObject),
    NeedsApproval(JsonObject),
    Denied,
}

pub fn enforced(permission: &ToolPermission, requirements: &ToolRequirements) -> JsonObject {
    let values = requirements.enforced.iter().chain(&permission.enforced);

    values
        .map(|(argument, value)| {
            let value = match value {
                EnforcedValue::Text(text) => Value::from(text.as_str()),
                EnforcedValue::Flag(flag) => Value::from(*flag),
            };
            (argument.clone(), value)
        })
        .collect()
}

impl ToolUse<'_> {
    pub async fn judge(&self, db: &Db, arguments: JsonObject) -> Result<Verdict> {
        let policy = find_control(db, self.bot_id).await?.map(|control| control.policy()).unwrap_or_default();
        let decision = policy.decision(self.plugin, &self.permission.name, self.binding);

        if policy.paused || decision == Decision::Deny || !self.accepts(&policy, &arguments) {
            return Ok(Verdict::Denied);
        }

        if !self.still_connected(db).await? {
            return Ok(Verdict::Denied);
        }

        if let Some(rule) = &self.requirements.subscription
            && !self.subscribed(db, rule, &arguments).await?
        {
            return Ok(Verdict::Denied);
        }

        let arguments = match &self.requirements.resource {
            Some(rule) => match resolve(rule, arguments).await? {
                Some(arguments) => arguments,
                None => return Ok(Verdict::Denied),
            },
            None => arguments,
        };

        Ok(match decision {
            Decision::Allow => Verdict::Allowed(arguments),
            Decision::Approval => Verdict::NeedsApproval(arguments),
            Decision::Deny => Verdict::Denied,
        })
    }

    fn accepts(&self, policy: &ControlUpdate, arguments: &JsonObject) -> bool {
        let known = self
            .permission
            .arguments
            .as_ref()
            .is_none_or(|known| arguments.keys().all(|argument| known.contains(argument)));
        let kept = enforced(self.permission, self.requirements)
            .iter()
            .all(|(argument, value)| arguments.get(argument) == Some(value));
        let granted = self.plugin.and_then(|plugin| policy.grant(plugin, &self.permission.name));
        let mut rules = self
            .permission
            .constraints
            .iter()
            .chain(&self.requirements.constraints)
            .chain(granted.iter().flat_map(|grant| &grant.constraints));

        known && kept && rules.all(|rule| rule.accepts(arguments))
    }

    async fn still_connected(&self, db: &Db) -> Result<bool> {
        let Some(binding) = self.binding else {
            return Ok(true);
        };
        let Some(plugin) = self.plugin else {
            return Ok(false);
        };

        let current = find_bot_connection(db, self.bot_id, plugin).await?;
        Ok(current.is_some_and(|current| current.version() == *binding))
    }

    async fn subscribed(&self, db: &Db, rule: &SubscriptionRule, arguments: &JsonObject) -> Result<bool> {
        let text = |argument: &str| arguments.get(argument).and_then(Value::as_str);
        let (Some(group), Some(target)) = (text(&rule.group), text(&rule.target)) else {
            return Ok(false);
        };

        if let Some(origin) = self.origin.filter(|origin| origin.name() == rule.event_type) {
            let source = origin.payload()?;
            let holds = |field: &str, wanted: &str| source.get(field).and_then(Value::as_str) == Some(wanted);

            if holds(&rule.group, group) && holds(&rule.target, target) {
                return Ok(true);
            }
        }

        let active = list_active_subscriptions(db, self.bot_id, &rule.event_type, utc_now()).await?;

        Ok(active.iter().any(|subscription| {
            let mut conditions = subscription.filter.conditions.iter();
            let in_group = conditions.clone().any(|condition| *condition.field == *rule.group);

            in_group
                && conditions.all(|condition| {
                    let wanted = match &*condition.field {
                        field if field == rule.group => group,
                        field if field == rule.target => target,
                        _ => return true,
                    };
                    let value = Some(ConditionValue::from(wanted));
                    condition.operator == SubscriptionOperator::Equals && condition.value == value
                })
        }))
    }
}

async fn resolve(rule: &ResourceRule, mut arguments: JsonObject) -> Result<Option<JsonObject>> {
    let Some(reference) = arguments.get(&rule.argument).and_then(Value::as_str) else {
        return Ok(None);
    };

    let found = (rule.lookup)(reference.to_owned()).await?;
    arguments.insert(rule.argument.clone(), found.identity.into());

    let in_scope = rule.values.as_ref().is_none_or(|allowed| {
        allowed.contains(&found.scope) && found.additional_scopes.iter().all(|scope| allowed.contains(scope))
    });
    let moved = rule.different_from.as_ref().is_none_or(|other| {
        arguments.get(other).is_some_and(|other| other.as_str() != Some(found.scope.as_str()))
    });

    Ok((in_scope && moved).then_some(arguments))
}

#[derive(Service)]
#[service(dyn Deliveries)]
pub struct DeliveryPolicy {
    db: Db,
}

#[async_trait]
impl Deliveries for DeliveryPolicy {
    async fn require(&self, check: DeliveryCheck) -> Result<JsonObject> {
        let delivery = ToolUse {
            bot_id: check.bot_id,
            plugin: Some(&check.plugin),
            binding: check.binding.as_ref(),
            permission: &check.permission,
            requirements: &check.requirements,
            origin: None,
        };

        match delivery.judge(&self.db, check.arguments).await? {
            Verdict::Allowed(arguments) => Ok(arguments),
            Verdict::NeedsApproval(_) | Verdict::Denied => {
                let reason = "Workflow delivery requires an explicit grant without interactive approval";
                Err(ControlStopped::new(reason).into())
            }
        }
    }
}
