use chrono::{DateTime, Utc};
use tanuki::prelude::*;

use crate::schema::{ObservationDetail, ObservationSource, OutcomeDetail, OutcomeResult};

pub struct Expectation {
    pub id: Uuid,
    pub request_id: Uuid,
    pub subject: String,
    pub expectation: String,
    pub evaluate_after: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl Expectation {
    pub fn detail(self, observations: Vec<ObservationDetail>) -> OutcomeDetail {
        OutcomeDetail {
            id: self.id,
            request_id: self.request_id,
            subject: self.subject,
            expectation: self.expectation,
            evaluate_after: self.evaluate_after,
            created_at: self.created_at,
            observations,
        }
    }
}

pub struct Observation {
    pub id: Uuid,
    pub outcome_id: Uuid,
    pub source: ObservationSource,
    pub source_id: Uuid,
    pub result: OutcomeResult,
    pub observation: String,
    pub evidence: Vec<String>,
    pub created_at: DateTime<Utc>,
}

impl Observation {
    pub fn detail(self) -> ObservationDetail {
        ObservationDetail {
            id: self.id,
            outcome_id: self.outcome_id,
            source: self.source,
            source_id: self.source_id,
            result: self.result,
            observation: self.observation,
            evidence: self.evidence,
            created_at: self.created_at,
        }
    }
}
