use chrono::{DateTime, Utc};
use garde::Validate;
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionOperator {
    Equals,
    NotEquals,
    Contains,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SubscriptionCondition {
    pub field: String,
    pub operator: SubscriptionOperator,
    pub value: Option<Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SubscriptionFilter {
    #[serde(default)]
    pub conditions: Vec<SubscriptionCondition>,
    #[serde(default)]
    pub in_conversation: bool,
}

#[derive(Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct SubscriptionDraft {
    pub event_type: String,
    pub filter: SubscriptionFilter,
}

#[derive(Debug, Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct Subscription {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub event_type: String,
    pub filter: SubscriptionFilter,
}

impl Subscription {
    pub fn created_at(&self) -> DateTime<Utc> {
        let created = self.id.get_timestamp().map(|created| created.to_unix());
        let created = created
            .and_then(|(seconds, fraction)| DateTime::from_timestamp(seconds.try_into().ok()?, fraction));
        created.unwrap_or(DateTime::UNIX_EPOCH)
    }
}
