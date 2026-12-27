use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::services::{Teams, TurnHistory};

use crate::marker::{self, needs_input};
use crate::models::ChatThread;
use crate::queries;
use crate::schema::ThreadStatus;

const SHARED: &str = "## Several people at once\n\
    Other people can write here while you work. Treat each message as a request of its own: answer it \
    right away with `send_message`, then go on with what you were doing, unless the message changes that \
    work. You see new messages only between steps, so run long commands in the background.";

#[derive(Service)]
pub struct ThreadTracker {
    db: Db,
    events: EventSink,
    history: Dep<dyn TurnHistory>,
    teams: Dep<dyn Teams>,
}

struct Address {
    user_id: Option<Uuid>,
    session_id: Uuid,
}

impl ThreadTracker {
    pub async fn instruct(&self, turn: &Turn, bot: &Bot) -> Result<Vec<String>> {
        let Some(address) = address_of(turn) else {
            return Ok(Vec::new());
        };
        let found = queries::find_session_thread(&self.db, turn.bot_id, address.session_id).await?;
        let Some(thread) = found.filter(|thread| thread.user_id == address.user_id) else {
            return Ok(Vec::new());
        };

        let mut sections = vec![marker::INSTRUCTIONS.to_owned()];

        if thread.audience() == MessageAudience::Shared {
            sections.push(SHARED.to_owned());
        }

        if let Some(team_id) = thread.team_id {
            let joined = self.teams.list_joined(bot).await?;
            let team = joined.into_iter().find(|team| team.id == team_id);
            sections.extend(team.map(|team| introduce(&team.name)));
        }

        Ok(sections)
    }

    pub async fn finish(&self, turn: &Turn, outcome: &TurnOutcome, at: DateTime<Utc>) -> Result {
        let (Some(address), Some(_)) = (address_of(turn), status_after(outcome)) else {
            return Ok(());
        };
        let found =
            queries::find_session_thread_for_update(&self.db, turn.bot_id, address.session_id).await?;
        let found = found
            .filter(|thread| thread.user_id == address.user_id && thread.status == ThreadStatus::Working);
        let Some(known) = found else {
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

        if let Some(user_id) = turn.initiator_user_id {
            self.events.emit(thread.status_changed(user_id)).await?;
        }

        Ok(())
    }

    async fn answers_latest(&self, turn: &Turn, thread: &ChatThread) -> Result<bool> {
        let Some(last_message_id) = thread.last_message_id else {
            return Ok(false);
        };

        if turn.origin_event_id == last_message_id {
            return Ok(true);
        }

        let latest = self.history.find_turn_outcome(last_message_id).await?;
        Ok(matches!(latest, Some(TurnOutcome::Skipped(skipped))
            if skipped.answered_by == Some(turn.origin_event_id)))
    }
}

fn introduce(team: &str) -> String {
    format!(
        "## Your team's thread\n\
        This conversation belongs to the team {team:?}, which you lead. Hand its work to the members with \
        `delegate_tasks`, and use this team unless someone asks for another."
    )
}

fn address_of(turn: &Turn) -> Option<Address> {
    let (owner, session_id) = turn.conversation_key.strip_prefix("api:")?.split_once(':')?;
    let user_id = if owner == "shared" { None } else { Some(owner.parse().ok()?) };
    Some(Address { user_id, session_id: session_id.parse().ok()? })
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
