use std::collections::{HashMap, HashSet};

use serde_json::Value;
use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::schema::JsonObject;
use tanuki::schema::subscription::{ConditionValue, SubscriptionCondition, SubscriptionOperator};

use crate::engine::MATCHES;
use crate::queries::event as events;
use crate::queries::subscription as queries;

pub fn partition(bot_id: Uuid, conversation_key: &str) -> String {
    format!("subscription:{bot_id}:{conversation_key}")
}

pub async fn list_matching(db: &Db, event: &On<dyn Conversational>) -> Result<Vec<Subscription>> {
    let occurrence = event.occurrence();
    let only = event.envelope().subscriptions.as_ref();
    let mut candidates = queries::list_candidate_subscriptions(db, occurrence.name(), only).await?;

    if candidates.is_empty() {
        return Ok(candidates);
    }

    let payload = occurrence.payload()?;
    let author = event.author_bot_id();
    candidates.retain(|subscription| {
        Some(subscription.bot_id) != author
            && subscription.filter.conditions.iter().all(|condition| holds(condition, &payload))
    });

    let asking: HashSet<_> = candidates
        .iter()
        .filter(|subscription| subscription.filter.in_conversation)
        .map(|subscription| subscription.bot_id)
        .collect();
    let taking_part = list_participants(db, asking, &event.conversation_key()).await?;
    let mut matched = HashSet::new();

    candidates.retain(|subscription| {
        let answers = !subscription.filter.in_conversation || taking_part.contains(&subscription.bot_id);
        answers && matched.insert(subscription.bot_id)
    });
    Ok(candidates)
}

async fn list_participants(db: &Db, bot_ids: HashSet<Uuid>, conversation_key: &str) -> Result<HashSet<Uuid>> {
    if bot_ids.is_empty() {
        return Ok(HashSet::new());
    }

    let partitions: HashMap<_, _> =
        bot_ids.iter().map(|bot_id| (partition(*bot_id, conversation_key), *bot_id)).collect();
    let keys: Vec<_> = partitions.keys().cloned().collect();
    let mut found: HashSet<_> = events::list_pending_partitions(db, MATCHES, &keys)
        .await?
        .iter()
        .filter_map(|key| partitions.get(key).copied())
        .collect();
    let remaining: Vec<_> = bot_ids.difference(&found).map(Uuid::to_string).collect();

    if !remaining.is_empty() {
        let known =
            events::list_conversation_bots(db, BotTurnRequested::NAME, &remaining, conversation_key).await?;
        found.extend(known.iter().filter_map(|bot_id| bot_id.parse::<Uuid>().ok()));
    }

    Ok(found)
}

fn holds(condition: &SubscriptionCondition, payload: &JsonObject) -> bool {
    let Some(actual) = payload.get(condition.field.as_str()) else {
        return false;
    };

    match condition.operator {
        SubscriptionOperator::Equals => comparable(actual) == condition.value,
        SubscriptionOperator::NotEquals => comparable(actual) != condition.value,
        SubscriptionOperator::Contains => actual
            .as_array()
            .is_some_and(|items| items.iter().any(|item| comparable(item) == condition.value)),
    }
}

fn comparable(value: &Value) -> Option<ConditionValue> {
    match value {
        Value::Null => None,
        Value::Bool(flag) => Some(ConditionValue::Flag(*flag)),
        Value::String(text) => Some(ConditionValue::Text(text.clone())),
        other => Some(ConditionValue::Text(other.to_string())),
    }
}
