use std::collections::HashSet;
use std::fmt;

use serde_json::Value;
use tanuki::clock::{iso_format, utc_now};
use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::queries::subscription as subscriptions;
use tanuki::schema::JsonObject;
use tanuki::schema::subscription::{
    ConditionValue, SubscriptionCondition, SubscriptionCreate, SubscriptionFilter, SubscriptionOperator,
};

use crate::events::{NotificationDelivered, WorkflowSaved};
use crate::queries;
use crate::schema::{TriggerOption, TriggerScope};

const BOT_FIELD: &str = "bot_id";

pub type TriggerFields = Vec<(String, Value)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Boolean,
    Integer,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldType {
    pub kind: FieldKind,
    pub nullable: bool,
}

impl fmt::Display for FieldType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self.kind {
            FieldKind::Boolean => "boolean",
            FieldKind::Integer => "integer",
            FieldKind::Text => "string",
        };
        write!(formatter, "{name}{}", if self.nullable { "?" } else { "" })
    }
}

pub fn requires_admin(kind: &Kind) -> bool {
    kind.name == BotDeleted::NAME || !kind.is::<dyn BotEvent>()
}

fn paths(kind: &Kind) -> impl Iterator<Item = (String, &'static str)> + use<> {
    let bot = kind.is::<dyn BotEvent>().then_some(BOT_FIELD);
    bot.into_iter().chain(kind.trigger_fields.iter().copied()).map(|path| (path.replace('.', "_"), path))
}

pub fn field_type(kind: &Kind, field: &str) -> Option<FieldType> {
    let path = paths(kind).find_map(|(name, path)| (name == field).then_some(path)).unwrap_or(field);
    find_type(&(kind.schema)(), path)
}

fn find_type(schema: &Value, path: &str) -> Option<FieldType> {
    let mut nullable = false;
    let mut found = schema;

    for part in path.split('.') {
        found = found.get("properties")?.get(part)?;

        while let Some(next) = unwrap_schema(schema, found, &mut nullable) {
            found = next;
        }
    }

    let named = match &found["type"] {
        Value::Array(names) => {
            nullable |= names.iter().any(|name| name == "null");
            names.iter().find(|name| *name != "null")?
        }
        name => name,
    };
    let kind = match named.as_str()? {
        "boolean" => FieldKind::Boolean,
        "integer" => FieldKind::Integer,
        "string" => FieldKind::Text,
        _ => return None,
    };

    Some(FieldType { kind, nullable })
}

fn unwrap_schema<'a>(root: &'a Value, schema: &'a Value, nullable: &mut bool) -> Option<&'a Value> {
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        return root.pointer(reference.strip_prefix('#')?);
    }

    let choices = schema.get("anyOf")?.as_array()?;
    *nullable |= choices.iter().any(|choice| choice["type"] == "null");
    choices.iter().find(|choice| choice["type"] != "null")
}

pub fn option(registry: &PluginRegistry, kind: &Kind, admin: bool) -> Option<TriggerOption> {
    if !kind.starts_workflows || (!admin && requires_admin(kind)) {
        return None;
    }

    let signals = kind.is::<dyn WorkflowSignal>();
    let observer = registry.observer(kind.name);

    if signals && !observer.is_some_and(|observer| observer.offers_signal(kind.name)) {
        return None;
    }

    let schema = (kind.schema)();
    let is_boolean = |path| find_type(&schema, path).is_some_and(|found| found.kind == FieldKind::Boolean);
    let scope = if kind.is::<dyn PersonalEvent>() {
        TriggerScope::Personal
    } else if requires_admin(kind) {
        TriggerScope::Workspace
    } else {
        TriggerScope::Bot
    };

    Some(TriggerOption {
        event_type: kind.name.to_owned(),
        plugin: registry.owner(kind.name).unwrap_or_else(|| source_of(kind)).to_owned(),
        fields: paths(kind).map(|(field, _)| field).collect(),
        scope: Some(scope),
        boolean_fields: paths(kind).filter(|(_, path)| is_boolean(path)).map(|(field, _)| field).collect(),
        reply: false,
        reply_result: false,
        requires_connection: signals,
        external_delivery: signals && observer.is_some_and(|observer| observer.supports_external_delivery()),
    })
}

pub fn source_of(kind: &Kind) -> &'static str {
    kind.name.split_once('.').map_or(kind.name, |(source, _)| source)
}

pub fn suits(option: &TriggerOption, draft: &SubscriptionCreate, bot_ids: &HashSet<Uuid>) -> bool {
    let known = |text: &str| text.parse().is_ok_and(|bot_id| bot_ids.contains(&bot_id));

    if draft.delivery != TurnDelivery::None || draft.filter.in_conversation {
        return false;
    }

    draft.filter.conditions.iter().all(|condition| {
        let field = condition.field.as_str();
        let partial = condition.operator == SubscriptionOperator::Contains;

        if !option.fields.iter().any(|offered| offered == field) {
            return false;
        }

        match &condition.value {
            Some(ConditionValue::Flag(_)) => is_boolean_field(option, field) && !partial,
            Some(ConditionValue::Text(text)) if field == BOT_FIELD => known(text) && !partial,
            Some(ConditionValue::Text(text)) => !is_boolean_field(option, field) && !text.trim().is_empty(),
            None => false,
        }
    })
}

fn is_boolean_field(option: &TriggerOption, field: &str) -> bool {
    option.boolean_fields.iter().any(|boolean| boolean == field)
}

pub fn accepts(filter: &SubscriptionFilter, fields: &[(String, Value)]) -> bool {
    filter.conditions.iter().all(|condition| {
        let field = fields.iter().find(|(name, _)| *name == condition.field.as_str());
        field.is_some_and(|(_, value)| holds(condition, value))
    })
}

fn holds(condition: &SubscriptionCondition, actual: &Value) -> bool {
    let actual = match actual {
        Value::Null => None,
        Value::Bool(flag) => Some(ConditionValue::Flag(*flag)),
        Value::String(text) => Some(ConditionValue::Text(text.clone())),
        other => Some(ConditionValue::Text(other.to_string())),
    };

    match (condition.operator, &actual, &condition.value) {
        (SubscriptionOperator::Equals, actual, expected) => actual == expected,
        (SubscriptionOperator::NotEquals, actual, expected) => actual != expected,
        (
            SubscriptionOperator::Contains,
            Some(ConditionValue::Text(actual)),
            Some(ConditionValue::Text(expected)),
        ) => actual.contains(expected),
        (SubscriptionOperator::Contains, ..) => false,
    }
}

pub fn read_fields(event: &Occurrence) -> Result<TriggerFields> {
    let payload = event.payload()?;
    let is_turn = event.is::<dyn TurnEvent>();

    Ok(paths(event.kind())
        .map(|(field, path)| match read(&payload, path) {
            Value::Null if is_turn && path == "origin_plugin" => (field, "api".into()),
            value => (field, value),
        })
        .collect())
}

fn read(payload: &JsonObject, path: &str) -> Value {
    let mut parts = path.split('.');
    let first = parts.next().and_then(|part| payload.get(part));

    match parts.fold(first, |value, part| value?.get(part)) {
        Some(value @ (Value::String(_) | Value::Bool(_))) => value.clone(),
        Some(Value::Number(number)) if !number.is_f64() => number.clone().into(),
        _ => Value::Null,
    }
}

pub fn describe(event: &Occurrence) -> Result<String> {
    let about = [
        ("event".to_owned(), event.name().into()),
        ("time".to_owned(), iso_format(&event.envelope.occurred_at).into()),
    ];
    Ok(render(about.into_iter().chain(read_fields(event)?)))
}

pub fn render(fields: impl IntoIterator<Item = (String, Value)>) -> String {
    let fields: Vec<_> =
        fields.into_iter().map(|(field, value)| format!("{}: {value}", Value::from(field))).collect();
    format!("{{{}}}", fields.join(", "))
}

pub fn matches(event: &Occurrence, subscription: &Subscription) -> Result<bool> {
    let Some(creator) = subscription.created_by_user_id else {
        return Ok(false);
    };

    let elsewhere = event.name() != subscription.event_type
        || event.on::<dyn WorkflowSignal>().is_some_and(|signal| signal.bot_id() != subscription.bot_id)
        || event.on::<dyn PersonalEvent>().is_some_and(|personal| personal.user_id() != creator)
        || event.on::<WorkflowSaved>().is_some_and(|saved| saved.subscription_id == subscription.id)
        || event
            .on::<BotSubscriptionCreated>()
            .is_some_and(|created| created.subscription_id == subscription.id);

    Ok(!elsewhere && accepts(&subscription.filter, &read_fields(event)?))
}

pub fn is_direct(event: &Occurrence) -> bool {
    event.on::<dyn TimedTrigger>().is_some_and(|timer| timer.direct())
}

pub fn is_internal(event: &Occurrence, registry: &PluginRegistry) -> bool {
    let hidden = |event_type: &str| registry.internal_types().contains(&event_type);

    event.on::<dyn TurnEvent>().is_some_and(|turn| registry.is_internal(turn.turn().origin_plugin.as_deref()))
        || event.on::<BotSubscriptionCreated>().is_some_and(|created| hidden(&created.event_type))
        || event.on::<BotSubscriptionDeleted>().is_some_and(|deleted| hidden(&deleted.event_type))
}

pub async fn list_started(db: &Db, event: &Occurrence) -> Result<Vec<Uuid>> {
    if is_direct(event) {
        return Ok(event.envelope.subscriptions.iter().flatten().copied().collect());
    }

    let silent = event.on::<NotificationDelivered>().is_some_and(|notification| notification.watchdog);

    if silent || !event.kind().starts_workflows {
        return Ok(Vec::new());
    }

    let mut started = Vec::new();

    for subscription in subscriptions::list_active_subscriptions(db, event.name(), utc_now(), None).await? {
        if matches(event, &subscription)? {
            started.push(subscription.id);
        }
    }

    if let Some(chain_id) = event.envelope.correlation_id.filter(|_| !started.is_empty()) {
        let running = queries::list_started_workflows(db, chain_id).await?;
        started.retain(|workflow_id| !running.contains(&workflow_id.to_string()));
    }

    Ok(started)
}
