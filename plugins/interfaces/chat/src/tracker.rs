use chrono::{DateTime, TimeDelta, Utc};
use tanuki::prelude::*;
use tanuki::services::TurnHistory;

use crate::marker::needs_input;
use crate::models::ChatThread;
use crate::queries;
use crate::schema::ThreadStatus;

const IDLE_PERIOD: TimeDelta = TimeDelta::hours(48);
const SETTLE_LIMIT: i64 = 200;

#[derive(Service)]
pub struct ThreadTracker {
    db: Db,
    events: EventSink,
    history: Dep<dyn TurnHistory>,
}

impl ThreadTracker {
    pub async fn is_thread(&self, turn: &Turn) -> Result<bool> {
        let Some((user_id, thread_id)) = thread_of(turn) else {
            return Ok(false);
        };

        Ok(queries::find_thread(&self.db, user_id, turn.bot_id, thread_id).await?.is_some())
    }

    pub async fn finish(&self, turn: &Turn, outcome: &TurnOutcome, at: DateTime<Utc>) -> Result {
        let (Some((user_id, thread_id)), Some(_)) = (thread_of(turn), status_after(outcome)) else {
            return Ok(());
        };
        let found = queries::find_thread_for_update(&self.db, user_id, turn.bot_id, thread_id).await?;
        let Some(known) = found.filter(|thread| thread.status == ThreadStatus::Working) else {
            return Ok(());
        };

        if !self.answers_latest(turn, &known).await? {
            return Ok(());
        }

        let latest = self.history.find_turn_outcome(turn.origin_event_id).await?;
        let Some(status) = latest.as_ref().and_then(status_after) else {
            return Ok(());
        };

        let thread = ChatThread { status, updated_at: at, ..known };
        queries::update_thread(&self.db, &thread).await?;
        self.events.emit(thread.status_changed()).await?;
        Ok(())
    }

    pub async fn settle(&self, at: DateTime<Utc>) -> Result {
        for thread in queries::update_idle_threads(&self.db, at - IDLE_PERIOD, SETTLE_LIMIT).await? {
            self.events.emit(thread.status_changed()).await?;
        }

        Ok(())
    }

    async fn answers_latest(&self, turn: &Turn, thread: &ChatThread) -> Result<bool> {
        if turn.origin_event_id == thread.last_message_id {
            return Ok(true);
        }

        let latest = self.history.find_turn_outcome(thread.last_message_id).await?;
        Ok(matches!(latest, Some(TurnOutcome::Skipped(skipped))
            if skipped.answered_by == Some(turn.origin_event_id)))
    }
}

fn thread_of(turn: &Turn) -> Option<(Uuid, Uuid)> {
    let (user_id, thread_id) = turn.conversation_key.strip_prefix("api:")?.split_once(':')?;
    Some((user_id.parse().ok()?, thread_id.parse().ok()?))
}

fn status_after(outcome: &TurnOutcome) -> Option<ThreadStatus> {
    match outcome {
        TurnOutcome::Completed(turn) if needs_input(&turn.text) => Some(ThreadStatus::NeedsInput),
        TurnOutcome::Completed(_) => Some(ThreadStatus::Done),
        TurnOutcome::Skipped(turn) if turn.answered_by.is_some() => None,
        TurnOutcome::Skipped(turn) if turn.reason == TurnSkipReason::Stopped => Some(ThreadStatus::Idle),
        TurnOutcome::Skipped(_) | TurnOutcome::Failed(_) => Some(ThreadStatus::Failed),
    }
}
