use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use tanuki::prelude::*;
use tanuki::protocol::TurnUsage;
use utoipa::IntoParams;

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct UsageFilter {
    pub bot_id: Option<Uuid>,
    #[serde(default = "week")]
    #[garde(range(min = 1, max = 30))]
    #[param(default = 7, minimum = 1, maximum = 30)]
    pub days: i64,
}

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TurnFilter {
    pub bot_id: Option<Uuid>,
    pub before: Option<Uuid>,
    #[garde(range(min = 1, max = 30))]
    #[param(minimum = 1, maximum = 30)]
    pub days: Option<i64>,
}

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EventFilter {
    pub bot_id: Option<Uuid>,
    pub before: Option<Uuid>,
}

#[schema]
pub struct EventListItem {
    pub id: Uuid,
    pub bot_id: Uuid,
    #[serde(rename = "type")]
    pub event_type: String,
    pub occurred_at: DateTime<Utc>,
    pub correlation_id: Uuid,
}

#[schema]
pub struct UsageListItem {
    pub bot_id: Option<Uuid>,
    pub turns: i64,
    pub metered: i64,
    pub priced: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_usd: Option<Decimal>,
}

#[schema]
pub struct UsageDetail {
    pub total: UsageListItem,
    pub bots: Vec<UsageListItem>,
}

#[schema]
pub struct TurnListItem {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub source: String,
    pub occurred_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub outcome: Option<String>,
    pub prompt: Option<String>,
    pub trigger: String,
    pub private: bool,
    pub usage: Option<TurnUsage>,
    pub correlation_id: Uuid,
    pub origin_id: Uuid,
    pub subscription_id: Option<Uuid>,
}

fn week() -> i64 {
    7
}
