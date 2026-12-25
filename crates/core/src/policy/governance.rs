use async_trait::async_trait;
use serde_json::Value;
use tanuki::Result;
use tanuki::db::Db;
use tanuki::event::Occurrence;
use tanuki::schema::JsonObject;
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::control::ControlUpdate;
use tanuki::schema::permission::{Decision, EnforcedValue, ToolPermission};
use tanuki::schema::subscription::{ConditionValue, SubscriptionCondition, SubscriptionOperator};
use tanuki::scope::Service;
use tanuki::services::{Deliveries, DeliveryCheck};
use tanuki::tool::CORE;
use tanuki::turn::{ControlStopped, ResourceRule, SubscriptionRule, ToolRequirements};
use uuid::Uuid;

use crate::queries::{connection, control, subscription};

pub struct ToolUse<'a> {
    pub bot_id: Uuid,
    pub plugin: Option<&'a str>,
    pub binding: Option<&'a BotConnectionVersion>,
    pub permission: &'a ToolPermission,
    pub requirements: &'a ToolRequirements,
    pub origin: Option<&'a Occurrence>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approver {
    Owner,
    Participant,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Allowed(JsonObject),
    NeedsApproval(JsonObject, Approver),
    Denied,
}

impl Verdict {
    pub fn joined(self, further: Self) -> Self {
        match (self, further) {
            (Self::Denied, _) | (_, Self::Denied) => Self::Denied,
            (first, Self::Allowed(_)) => first,
            (Self::NeedsApproval(arguments, Approver::Owner), Self::NeedsApproval(..)) => {
                Self::NeedsApproval(arguments, Approver::Owner)
            }
            (
                Self::Allowed(arguments) | Self::NeedsApproval(arguments, Approver::Participant),
                Self::NeedsApproval(_, approver),
            ) => Self::NeedsApproval(arguments, approver),
        }
    }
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

pub async fn decide(db: &Db, bot_id: Uuid, plugin: &str, permission: &str) -> Result<Decision> {
    let control = control::find_control(db, bot_id).await?;
    let connected = connection::find_bot_connection(db, bot_id, plugin).await?;
    let binding = connected.map(|connected| connected.version());
    let policy = control.map(|control| control.policy()).unwrap_or_default();
    Ok(policy.decision(Some(plugin), permission, binding.as_ref()))
}

impl<'a> ToolUse<'a> {
    pub fn of(check: &'a DeliveryCheck, origin: Option<&'a Occurrence>) -> Self {
        Self {
            bot_id: check.bot_id,
            plugin: Some(&check.plugin),
            binding: check.binding.as_ref(),
            permission: &check.permission,
            requirements: &check.requirements,
            origin,
        }
    }

    pub async fn judge(&self, db: &Db, arguments: JsonObject) -> Result<Verdict> {
        let policy =
            control::find_control(db, self.bot_id).await?.map(|control| control.policy()).unwrap_or_default();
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
            Decision::Allow if self.permission.confirm => {
                Verdict::NeedsApproval(arguments, Approver::Participant)
            }
            Decision::Allow => Verdict::Allowed(arguments),
            Decision::Approval => Verdict::NeedsApproval(arguments, Approver::Owner),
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
        let granted = policy.grant(self.plugin.unwrap_or(CORE), &self.permission.name);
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

        let current = connection::find_bot_connection(db, self.bot_id, plugin).await?;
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

        let active = subscription::list_candidate_subscriptions(db, &rule.event_type, None).await?;

        let mut owned = active.iter().filter(|subscription| subscription.bot_id == self.bot_id);

        Ok(owned.any(|subscription| {
            let conditions = &subscription.filter.conditions;
            names(conditions, &rule.group, group) && names(conditions, &rule.target, target)
        }))
    }
}

fn names(conditions: &[SubscriptionCondition], field: &str, wanted: &str) -> bool {
    let value = Some(ConditionValue::from(wanted));
    let mut about = conditions.iter().filter(|condition| *condition.field == *field).peekable();

    about.peek().is_some()
        && about
            .all(|condition| condition.operator == SubscriptionOperator::Equals && condition.value == value)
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
        let arguments = check.arguments.clone();

        match ToolUse::of(&check, None).judge(&self.db, arguments).await? {
            Verdict::Allowed(arguments) => Ok(arguments),
            Verdict::NeedsApproval(..) | Verdict::Denied => {
                let reason = "Workflow delivery requires an explicit grant without interactive approval";
                Err(ControlStopped::new(reason).into())
            }
        }
    }
}
