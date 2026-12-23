use std::collections::HashMap;

use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::prelude::*;
use tanuki::schema::Invalid;

use crate::errors::OutcomeError;
use crate::events::{ExpectationCreated, ObservationRecorded};
use crate::models::Observation;
use crate::queries;
use crate::schema::{
    ObservationCreate, ObservationDetail, ObservationSource, OutcomeCreate, OutcomeDetail, OutcomeResult,
    OutcomeSearch, Statement,
};

#[derive(Service)]
pub struct OutcomeService {
    db: Db,
    events: EventSink,
}

impl OutcomeService {
    pub async fn track(&self, context: &ToolContext, draft: OutcomeCreate) -> Result<OutcomeDetail> {
        let created = ExpectationCreated {
            bot_id: context.bot.id,
            memory_actor_id: context.memory_actor_id.clone(),
            request_id: self.turn()?,
            draft,
        }
        .draft();
        let expectation = queries::create_expectation(&self.db, &created).await?;

        self.events.emit(created).await?;
        Ok(expectation.detail(Vec::new()))
    }

    pub async fn record(&self, context: &ToolContext, draft: ObservationCreate) -> Result<ObservationDetail> {
        let (bot_id, actor) = (context.bot.id, &context.memory_actor_id);

        if !queries::exists_expectation(&self.db, bot_id, actor, draft.outcome_id).await? {
            return Err(OutcomeError::OutOfScope.into());
        }

        let source_id = self.turn()?;
        self.save(ObservationRecorded { bot_id, source: ObservationSource::Model, source_id, draft }).await
    }

    pub async fn search(&self, context: &ToolContext, search: OutcomeSearch) -> Result<Vec<OutcomeDetail>> {
        let actors = [context.memory_actor_id.clone(), PUBLIC_MEMORY_ACTOR.to_owned()];
        let found = queries::list_expectations(&self.db, context.bot.id, &actors, &search).await?;
        let ids: Vec<Uuid> = found.iter().map(|expectation| expectation.id).collect();
        let mut observations: HashMap<Uuid, Vec<ObservationDetail>> = HashMap::new();

        for observation in queries::list_observations(&self.db, &ids).await? {
            observations.entry(observation.outcome_id).or_default().push(Observation::detail(observation));
        }

        Ok(found
            .into_iter()
            .map(|expectation| {
                let observed = observations.remove(&expectation.id).unwrap_or_default();
                expectation.detail(observed)
            })
            .collect())
    }

    pub async fn observe(
        &self,
        source: ObservationSource,
        source_id: Uuid,
        bot_id: Uuid,
        request_id: Uuid,
        observation: String,
    ) -> Result {
        let observation: Statement =
            observation.try_into().map_err(|reason: String| Invalid::new("observation", reason))?;

        for outcome_id in queries::list_reply_expectations(&self.db, bot_id, request_id).await? {
            let draft = ObservationCreate {
                outcome_id,
                result: OutcomeResult::Unknown,
                observation: observation.clone(),
                evidence: Vec::new(),
            };
            self.save(ObservationRecorded { bot_id, source, source_id, draft }).await?;
        }

        Ok(())
    }

    async fn save(&self, recorded: ObservationRecorded) -> Result<ObservationDetail> {
        let recorded = recorded.draft();
        let observation = queries::create_observation(&self.db, &recorded).await?;

        self.events.emit(recorded).await?;
        Ok(observation.detail())
    }

    fn turn(&self) -> Result<Uuid> {
        let cause = self.events.cause().filter(|cause| cause.is::<BotTurnRequested>());
        Ok(cause.map(Occurrence::id).ok_or(OutcomeError::TurnRequired)?)
    }
}
