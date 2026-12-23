use chrono::{DateTime, Utc};
use sqlx::types::Json;
use uuid::Uuid;

use crate::events::TurnDelivery;
use crate::schema::conversation::Conversation;
use crate::schema::subscription::{SubscriptionDetail, SubscriptionFilter, SubscriptionOrigin};

#[derive(Clone, Debug)]
pub struct Subscription {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub event_type: String,
    pub filter: Json<SubscriptionFilter>,
    pub instruction: Option<String>,
    pub delivery: TurnDelivery,
    pub origin: SubscriptionOrigin,
    pub created_by: String,
    pub created_by_user_id: Option<Uuid>,
    pub expires_at: Option<DateTime<Utc>>,
    pub home: Option<Json<Conversation>>,
    pub created_at: DateTime<Utc>,
}

impl Subscription {
    pub fn detail(&self) -> SubscriptionDetail {
        SubscriptionDetail {
            id: self.id,
            event_type: self.event_type.clone(),
            filter: self.filter.0.clone(),
            instruction: self.instruction.clone(),
            delivery: self.delivery,
            origin: self.origin,
            created_by: self.created_by.clone(),
            expires_at: self.expires_at,
            created_at: self.created_at,
        }
    }
}
