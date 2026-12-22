use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::events::TurnDelivery;
use crate::schema::schema;
use crate::{stored_by_name, text};

text!(pub SubscriptionField(1..=64) matching r"^[a-z][a-z0-9_]{0,63}$");
text!(pub SubscriptionInstruction(1..=4000, trim));
text!(pub EventTypeName(0..=100));

#[schema]
#[derive(Default)]
pub enum SubscriptionOrigin {
    #[default]
    User,
    Bot,
    System,
}

stored_by_name!(SubscriptionOrigin);

#[schema]
pub enum SubscriptionOperator {
    Equals,
    NotEquals,
    Contains,
}

#[schema]
#[derive(Eq)]
#[serde(untagged)]
pub enum ConditionValue {
    Text(String),
    Flag(bool),
}

#[schema]
#[derive(Eq)]
pub struct SubscriptionCondition {
    pub field: SubscriptionField,
    pub operator: SubscriptionOperator,
    pub value: Option<ConditionValue>,
}

impl SubscriptionCondition {
    pub fn equals(field: &str, value: impl Into<ConditionValue>) -> Self {
        Self {
            field: field
                .parse()
                .unwrap_or_else(|reason| panic!("invalid field {field:?}: {reason}")),
            operator: SubscriptionOperator::Equals,
            value: Some(value.into()),
        }
    }
}

impl From<&str> for ConditionValue {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for ConditionValue {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<bool> for ConditionValue {
    fn from(flag: bool) -> Self {
        Self::Flag(flag)
    }
}

#[schema]
#[derive(Default, Eq)]
pub struct SubscriptionFilter {
    #[serde(default)]
    pub conditions: Vec<SubscriptionCondition>,
    #[serde(default)]
    pub in_conversation: bool,
}

#[schema]
pub struct SubscriptionCreate {
    pub event_type: EventTypeName,
    pub filter: SubscriptionFilter,
    #[serde(default)]
    pub instruction: Option<SubscriptionInstruction>,
    #[serde(default)]
    pub delivery: TurnDelivery,
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
}

#[schema]
pub struct SubscriptionDelete {
    pub subscription_id: Uuid,
}

#[schema]
pub struct SubscriptionDetail {
    pub id: Uuid,
    pub event_type: String,
    pub filter: SubscriptionFilter,
    pub instruction: Option<String>,
    pub delivery: TurnDelivery,
    #[serde(default)]
    pub origin: SubscriptionOrigin,
    pub created_by: String,
    pub expires_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[schema]
pub struct SubscriptionTypeListItem {
    pub event_type: String,
    pub plugin: String,
    pub fields: Vec<String>,
}
