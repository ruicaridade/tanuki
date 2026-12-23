use async_trait::async_trait;
use chrono::{DateTime, Utc};
use tanuki::Result;
use tanuki::event::{Event, EventSink, Occurrence, On};
use tanuki::events::{BotTurnCompleted, BotTurnRequested, TURN_OUTCOMES, TurnOutcome};
use tanuki::scope::Service;
use tanuki::services::TurnHistory;
use uuid::Uuid;

use crate::queries::event as queries;
use crate::queries::event::{EventRecord, PendingTurns};

#[derive(Service)]
#[service(dyn TurnHistory)]
pub struct TurnHistoryService {
    events: EventSink,
}

impl TurnHistoryService {
    pub async fn list_pending_turns(
        &self,
        running: &On<BotTurnRequested>,
    ) -> Result<Vec<On<BotTurnRequested>>> {
        let after = Some((running.occurred_at(), running.id()));
        self.list_unfinished_turns(running.turn.bot_id, &running.turn.conversation_key, after).await
    }

    pub async fn list_unfinished_turns(
        &self,
        bot_id: Uuid,
        conversation_key: &str,
        after: Option<(DateTime<Utc>, Uuid)>,
    ) -> Result<Vec<On<BotTurnRequested>>> {
        let pending = PendingTurns {
            event_type: BotTurnRequested::NAME,
            outcome_types: &TURN_OUTCOMES,
            bot_id,
            conversation_key,
            after,
        };
        let records = queries::list_pending_bot_turns(self.events.db(), pending).await?;
        let turns =
            records.into_iter().map(|record| Ok(self.parse(record)?.on())).collect::<Result<Vec<_>>>()?;
        Ok(turns.into_iter().flatten().collect())
    }

    fn parse(&self, record: EventRecord) -> Result<Occurrence> {
        self.events.log().parse(&record.kind, record.payload.0)
    }
}

#[async_trait]
impl TurnHistory for TurnHistoryService {
    async fn find_turn_outcome(&self, origin_event_id: Uuid) -> Result<Option<TurnOutcome>> {
        let found = queries::find_turn_outcome(self.events.db(), origin_event_id, &TURN_OUTCOMES).await?;
        let outcome = found.map(|record| self.parse(record)).transpose()?;
        Ok(outcome.as_ref().and_then(TurnOutcome::read))
    }

    async fn find_last_turn(
        &self,
        bot_id: Uuid,
        conversation_key: &str,
    ) -> Result<Option<On<BotTurnCompleted>>> {
        let kind = BotTurnCompleted::NAME;
        let found = queries::find_last_bot_turn(self.events.db(), kind, bot_id, conversation_key).await?;
        Ok(found.map(|record| self.parse(record)).transpose()?.and_then(|turn| turn.on()))
    }
}
