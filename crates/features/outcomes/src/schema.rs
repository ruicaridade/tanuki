use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::schema::text::text;

text!(pub Subject(1..=300, trim));
text!(pub Statement(1..=2000, trim));

#[schema]
#[derive(sqlx::Type)]
#[sqlx(type_name = "varchar", rename_all = "snake_case")]
pub enum OutcomeResult {
    Succeeded,
    Failed,
    Unknown,
    Pending,
}

#[schema]
#[derive(sqlx::Type)]
#[sqlx(type_name = "varchar", rename_all = "snake_case")]
pub enum ObservationSource {
    Model,
    Human,
    Integration,
}

#[schema]
pub struct OutcomeCreate {
    pub subject: Subject,
    pub expectation: Statement,
    pub evaluate_after: Option<DateTime<Utc>>,
}

#[schema]
pub struct ObservationCreate {
    pub outcome_id: Uuid,
    pub result: OutcomeResult,
    pub observation: Statement,
    #[serde(default)]
    #[garde(length(max = 10))]
    pub evidence: Vec<Statement>,
}

#[schema]
pub struct ObservationDetail {
    pub id: Uuid,
    pub outcome_id: Uuid,
    pub source: ObservationSource,
    pub source_id: Uuid,
    pub result: OutcomeResult,
    pub observation: String,
    pub evidence: Vec<String>,
    pub created_at: DateTime<Utc>,
}

#[schema]
pub struct OutcomeDetail {
    pub id: Uuid,
    pub request_id: Uuid,
    pub subject: String,
    pub expectation: String,
    pub evaluate_after: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub observations: Vec<ObservationDetail>,
}

#[schema]
pub struct OutcomeSearch {
    pub subject: Option<Subject>,
    pub outcome_id: Option<Uuid>,
    #[serde(default = "search_limit")]
    #[garde(range(min = 1, max = 30))]
    pub limit: i64,
}

fn search_limit() -> i64 {
    10
}
