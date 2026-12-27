use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use tanuki::Result;
use tanuki::event::{Event, EventSink, Occurrence, On};
use tanuki::events::{BotMessageRequested, BotTurnCompleted, BotTurnRequested, TURN_OUTCOMES, TurnOutcome};
use tanuki::models::TeamTask;
use tanuki::protocol::{ActivityEntry, TURN_ENTRIES, ToolStatus, TurnActivity};
use tanuki::schema::control::TaskStatus;
use tanuki::scope::Service;
use tanuki::services::{TurnHistory, TurnReply};
use uuid::Uuid;

use crate::queries::event as queries;
use crate::queries::event::{EventRecord, PendingTurns};
use crate::queries::{activity, task as tasks};
use crate::services::message::SEND_MESSAGE;

const TASKS: &str = "tasks";
const HAND_OFF: &str = "hand_off";
const FIRST_ANSWER: u32 = TURN_ENTRIES / 2;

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

    async fn list_answers(&self, origin_event_id: Uuid) -> Result<Vec<On<BotMessageRequested>>> {
        let kind = BotMessageRequested::NAME;
        let records = queries::list_correlated_events(self.events.db(), origin_event_id, kind).await?;
        let sent = records.into_iter().map(|record| self.parse(record)).collect::<Result<Vec<_>>>()?;
        let answers = |message: &On<BotMessageRequested>| {
            message.answered().is_some_and(|turn| turn.origin_event_id == origin_event_id)
        };
        Ok(sent.iter().filter_map(Occurrence::on).filter(answers).collect())
    }

    fn parse(&self, record: EventRecord) -> Result<Occurrence> {
        self.events.log().parse(&record.kind, record.payload.0)
    }
}

fn read_reply(event: &Occurrence, answered: &HashSet<Uuid>) -> Option<(Uuid, TurnReply)> {
    let reply = |text: &str| TurnReply {
        id: event.id(),
        occurred_at: event.envelope.occurred_at,
        text: text.to_owned(),
    };

    if let Some(message) = event.on::<BotMessageRequested>() {
        return Some((message.answered()?.origin_event_id, reply(&message.text)));
    }

    let completed = event.on::<BotTurnCompleted>()?;
    let repeats = event.envelope.causation_id.is_some_and(|request_id| answered.contains(&request_id));
    (!completed.silent && !repeats).then(|| (completed.turn.origin_event_id, reply(&completed.text)))
}

fn narrate(reported: Vec<ActivityEntry>, texts: Vec<String>) -> Vec<ActivityEntry> {
    let sends = |entry: &ActivityEntry| {
        matches!(entry, ActivityEntry::Tool { tool, status, .. }
            if tool == SEND_MESSAGE && *status != ToolStatus::Failed)
    };
    let calls = reported.iter().filter(|entry| sends(entry)).count();
    let earlier = texts.len().saturating_sub(calls);
    let mut texts = texts.into_iter().zip(FIRST_ANSWER..).map(|(text, id)| ActivityEntry::Text { id, text });
    let mut entries: Vec<_> = texts.by_ref().take(earlier).collect();

    for entry in reported {
        match &entry {
            sending if sends(sending) => entries.extend(texts.next()),
            ActivityEntry::Tool { tool, .. } if tool == SEND_MESSAGE => {}
            _ => entries.push(entry),
        }
    }

    entries
}

fn hand_off(task: &TeamTask, id: u32) -> ActivityEntry {
    let waiting = task.awaiting_approval && task.status == TaskStatus::Running;
    let name = &task.bot_display_name;

    ActivityEntry::Tool {
        id,
        tool: HAND_OFF.to_owned(),
        detail: Some(if waiting { format!("{name} (needs approval)") } else { name.clone() }),
        status: match task.status {
            TaskStatus::Queued | TaskStatus::Running | TaskStatus::Waiting => ToolStatus::Running,
            TaskStatus::Completed => ToolStatus::Done,
            TaskStatus::Failed | TaskStatus::Skipped | TaskStatus::Stopped => ToolStatus::Failed,
        },
    }
}

#[async_trait]
impl TurnHistory for TurnHistoryService {
    async fn find_turn_outcome(&self, origin_event_id: Uuid) -> Result<Option<TurnOutcome>> {
        if tasks::exists_unanswered_batch(self.events.db(), origin_event_id, &TURN_OUTCOMES).await? {
            return Ok(None);
        }

        let found = queries::find_turn_outcome(self.events.db(), origin_event_id, &TURN_OUTCOMES).await?;
        let outcome = found.map(|record| self.parse(record)).transpose()?;
        Ok(outcome.as_ref().and_then(TurnOutcome::read))
    }

    async fn read_progress(&self, origin_event_id: Uuid) -> Result<TurnActivity> {
        let kind = BotTurnRequested::NAME;
        let turns = activity::list_turn_progress(self.events.db(), origin_event_id, kind).await?;
        let handed_on = activity::list_team_tasks(self.events.db(), origin_event_id).await?;
        let sent = self.list_answers(origin_event_id).await?;
        let mut entries = Vec::new();

        for (turn, first) in turns.into_iter().zip((0..).step_by(TURN_ENTRIES as usize)) {
            let reported = turn.activity.map(|activity| activity.0.entries).unwrap_or_default();
            let answers =
                sent.iter().filter(|message| message.envelope().causation_id == Some(turn.request_id));
            let texts = answers.map(|message| message.text.clone()).collect();
            entries.extend(narrate(reported, texts).into_iter().map(|entry| entry.shifted(first)));

            if turn.tasks > 0 {
                entries.push(ActivityEntry::Tool {
                    id: first + TURN_ENTRIES - 1,
                    tool: TASKS.to_owned(),
                    detail: Some(format!("{} of {} finished", turn.finished_tasks, turn.tasks)),
                    status: if turn.waiting { ToolStatus::Running } else { ToolStatus::Done },
                });
            }

            let asked = handed_on.iter().filter(|task| task.request_id == turn.request_id);
            let ids = (0..first + TURN_ENTRIES - 1).rev();
            entries.extend(asked.zip(ids).map(|(task, id)| hand_off(task, id)));
        }

        Ok(TurnActivity { entries })
    }

    async fn list_replies(&self, origin_event_ids: &[Uuid]) -> Result<HashMap<Uuid, Vec<TurnReply>>> {
        let kinds = [BotMessageRequested::NAME, BotTurnCompleted::NAME];
        let records = queries::list_chain_events(self.events.db(), origin_event_ids, &kinds).await?;
        let events = records.into_iter().map(|record| self.parse(record)).collect::<Result<Vec<_>>>()?;
        let sent = events.iter().filter_map(Occurrence::on::<BotMessageRequested>);
        let answers = sent.filter(|message| message.answered().is_some());
        let answered: HashSet<_> = answers.filter_map(|message| message.envelope().causation_id).collect();
        let mut replies = HashMap::<_, Vec<_>>::new();

        for (origin_event_id, reply) in events.iter().filter_map(|event| read_reply(event, &answered)) {
            replies.entry(origin_event_id).or_default().push(reply);
        }

        Ok(replies)
    }

    async fn list_team_tasks(&self, origin_event_id: Uuid) -> Result<Vec<TeamTask>> {
        activity::list_team_tasks(self.events.db(), origin_event_id).await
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
