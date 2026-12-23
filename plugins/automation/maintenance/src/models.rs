use chrono::{DateTime, Utc};
use rust_decimal::Decimal;

#[derive(Clone, Debug)]
pub struct HealthCounts {
    pub family: String,
    pub last_activity: DateTime<Utc>,
    pub runs: i64,
    pub failures: i64,
    pub attempts: i64,
    pub applied: i64,
    pub approved: i64,
    pub verified: i64,
    pub notices: i64,
    pub audits: i64,
    pub matches: i64,
    pub mismatches: i64,
}

#[derive(Clone, Debug, Default)]
pub struct HealthCosts {
    pub family: String,
    pub audit: Decimal,
    pub verification: Decimal,
    pub repair: Decimal,
    pub unpriced: i64,
}
