use tanuki::prelude::*;

use crate::schema::{ObservationCreate, ObservationSource, OutcomeCreate};

#[event("outcomes.expectation.created", is(BotEvent))]
pub struct ExpectationCreated {
    pub bot_id: Uuid,
    pub memory_actor_id: String,
    pub request_id: Uuid,
    pub draft: OutcomeCreate,
}

#[event("outcomes.observation.recorded", is(BotEvent))]
pub struct ObservationRecorded {
    pub bot_id: Uuid,
    pub source: ObservationSource,
    pub source_id: Uuid,
    pub draft: ObservationCreate,
}
