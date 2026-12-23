use serde_json::json;
use sqlx::types::Json;
use tanuki::prelude::*;
use tanuki::schema::control::TaskLimits;
use tanuki::text;

use crate::prompts::PROMPTS;
use crate::queries::task::{BotTask, TaskBatch, TaskOutcome, TaskStatus};
use crate::queries::{control as controls, session as sessions, task as queries};
use crate::services::control::ControlService;
use crate::services::turn_runner::session_id;

const ROUNDS: i32 = 3;
const RESULTS_LENGTH: usize = 120_000;
const SHOWN_TEXT: usize = 300;
const CUT: &str = "\n[The rest was cut]";
const NO_ANSWER: &str = "It ended without an answer.";
const OVER_BUDGET: &str = "It never started, because the tasks reached their spending limit.";
const NEXT: &str = "The tasks are running. Tell the person in a sentence what you started, then end your \
    turn. The results start your next turn in this conversation.";

text!(pub TaskText(1..=4000, trim));

#[derive(Debug, thiserror::Error, Failure)]
pub enum TaskError {
    #[error("You can hand out tasks only in a conversation where your reply is posted")]
    #[failure(status = CONFLICT, name = "TasksUnavailableError")]
    Unavailable,
    #[error("You can hand out at most {limit} tasks for one request, and {used} of them are used")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "TooManyTasksError")]
    TooMany { limit: u16, used: i64 },
    #[error("Tasks from this conversation are already running. Wait for their results or stop them first")]
    #[failure(status = CONFLICT, name = "TasksRunningError")]
    Running,
    #[error("You already handed out tasks {ROUNDS} times for this request. Finish it with what you have")]
    #[failure(status = CONFLICT, name = "TooManyTaskRoundsError")]
    TooManyRounds,
}

#[schema]
pub struct TaskBatchDetail {
    pub tasks: usize,
    pub at_once: u16,
    pub can_change_things: bool,
    pub next: String,
}

#[derive(Service)]
pub struct TaskService {
    events: EventSink,
    control: Dep<ControlService>,
}

impl TaskService {
    pub async fn hand_out(&self, context: &ToolContext, texts: &[TaskText]) -> Result<TaskBatchDetail> {
        let db = self.events.db();
        let cause = context.events.cause().and_then(|cause| cause.on::<BotTurnRequested>());
        let request = cause.filter(|_| context.replies()).ok_or(TaskError::Unavailable)?;
        let limits = controls::get_control_for_update(db, context.bot.id).await?.tasks();

        let used = queries::count_origin_tasks(db, context.bot.id, request.turn.origin_event_id).await?;

        if used + i64::try_from(texts.len()).unwrap_or(i64::MAX) > limits.per_request.into() {
            return Err(TaskError::TooMany { limit: limits.per_request, used }.into());
        }

        let conversation_key = &request.turn.conversation_key;
        let open = queries::find_open_batch(db, context.bot.id, conversation_key).await?;

        if open.is_some() || queries::exists_request_batch(db, request.id()).await? {
            return Err(TaskError::Running.into());
        }

        let previous = match request.finished_batch_id {
            Some(batch_id) => queries::find_batch(db, batch_id).await?,
            None => None,
        };
        let batch = TaskBatch {
            id: Uuid::now_v7(),
            bot_id: context.bot.id,
            request_id: request.id(),
            origin_event_id: request.turn.origin_event_id,
            conversation_key: conversation_key.clone(),
            participants: Json(context.participants.all()),
            round: previous.map_or(1, |batch| batch.round + 1),
        };

        if batch.round > ROUNDS {
            return Err(TaskError::TooManyRounds.into());
        }

        let ids: Vec<_> = texts.iter().map(|_| Uuid::now_v7()).collect();
        let texts: Vec<_> = texts.iter().map(ToString::to_string).collect();
        queries::create_batch(db, &batch).await?;
        queries::create_tasks(db, batch.id, &ids, &texts).await?;
        self.start_queued(context.bot.id, &limits).await?;

        Ok(TaskBatchDetail {
            tasks: texts.len(),
            at_once: limits.at_once,
            can_change_things: limits.allow_changes,
            next: NEXT.to_owned(),
        })
    }

    pub async fn record(&self, turn: &Turn, outcome: &TurnOutcome) -> Result {
        let db = self.events.db();
        controls::create_control(db, turn.bot_id).await?;

        let Some(control) = controls::find_control_for_update(db, turn.bot_id).await? else {
            return Ok(());
        };
        let Some(task_id) = turn.task_id else {
            return Ok(());
        };

        sessions::delete_session(db, &session_id(turn)).await?;

        if !queries::update_running_task(db, task_id, read(outcome)).await? {
            return Ok(());
        }

        self.start_queued(turn.bot_id, &control.tasks()).await?;

        for batch in queries::list_settled_batches(db, turn.bot_id).await? {
            self.finish(&batch).await?;
        }

        Ok(())
    }

    pub async fn stop(&self, bot: &Bot, user: Option<&User>, conversation_key: &str) -> Result<bool> {
        let db = self.events.db();
        controls::get_control_for_update(db, bot.id).await?;

        let Some(batch) = queries::find_open_batch(db, bot.id, conversation_key).await? else {
            return Ok(false);
        };

        for request_id in queries::list_running_requests(db, batch.id).await? {
            if let Some(request) = self.events.get_as::<BotTurnRequested>(request_id).await? {
                self.control.stop_turn(bot, user, &request).await?;
            }
        }

        queries::update_stopped_tasks(db, batch.id).await?;
        queries::update_finished_batch(db, batch.id, None).await?;

        let ended = [BotTurnCompleted::NAME, BotTurnFailed::NAME];

        if self.events.exists_caused(batch.request_id, &ended).await?
            && let Some(request) = self.events.get_as::<BotTurnRequested>(batch.request_id).await?
        {
            let stopped = request.skipped(TurnSkipReason::Stopped);
            self.events.emit(stopped.caused_by(request.envelope())).await?;
        }

        Ok(true)
    }

    pub async fn participants(&self, request: &BotTurnRequested) -> Result<Vec<Option<Uuid>>> {
        let db = self.events.db();
        let batch = match (request.turn.task_id, request.finished_batch_id) {
            (Some(task_id), _) => queries::find_task_batch(db, task_id).await?,
            (None, Some(batch_id)) => queries::find_batch(db, batch_id).await?,
            (None, None) => None,
        };
        Ok(batch.map(|batch| batch.participants.0).unwrap_or_default())
    }

    pub async fn may_change_things(&self, bot_id: Uuid) -> Result<bool> {
        let control = controls::find_control(self.events.db(), bot_id).await?;
        Ok(control.is_some_and(|control| control.tasks().allow_changes))
    }

    pub async fn introduce(&self, bot_id: Uuid) -> Result<String> {
        let control = controls::find_control(self.events.db(), bot_id).await?;
        let limits = control.map(|control| control.tasks()).unwrap_or_default();
        let length = RESULTS_LENGTH / usize::from(limits.per_request);
        PROMPTS.render("task.md.j2", json!({ "length": length, "changes": limits.allow_changes }))
    }

    pub async fn report(&self, batch_id: Uuid) -> Result<String> {
        let tasks = queries::list_tasks(self.events.db(), batch_id).await?;
        let limit = fair_length(&tasks, RESULTS_LENGTH);
        let described: Vec<_> = tasks
            .iter()
            .map(|task| {
                json!({
                    "position": task.position,
                    "status": task.status,
                    "text": shortened(&task.text, SHOWN_TEXT),
                    "result": shortened(result_of(task), limit),
                })
            })
            .collect();
        PROMPTS.render("task_results.md.j2", json!({ "tasks": described }))
    }

    async fn start_queued(&self, bot_id: Uuid, limits: &TaskLimits) -> Result {
        let db = self.events.db();
        queries::update_unaffordable_tasks(db, bot_id, limits.budget_usd).await?;

        let running = queries::count_running_tasks(db, bot_id).await?;
        let free = (i64::from(limits.at_once) - running).max(0);

        for task in queries::list_queued_tasks(db, bot_id, free).await? {
            if let Some(request) = self.find_request(task.batch_id).await? {
                self.start(&request, task).await?;
            }
        }

        Ok(())
    }

    async fn find_request(&self, batch_id: Uuid) -> Result<Option<On<BotTurnRequested>>> {
        match queries::find_batch(self.events.db(), batch_id).await? {
            Some(batch) => self.events.get_as(batch.request_id).await,
            None => Ok(None),
        }
    }

    async fn start(&self, parent: &On<BotTurnRequested>, task: BotTask) -> Result {
        let conversation_key = format!("{}:task:{}", parent.turn.conversation_key, task.id);
        let asked = BotTaskRequested { bot_id: parent.turn.bot_id, task_id: task.id, text: task.text };
        let asked = self.events.emit(asked.caused_by(parent.envelope())).await?;

        let request = BotTurnRequested {
            turn: Turn {
                bot_id: parent.turn.bot_id,
                origin_event_id: asked.id,
                origin_plugin: None,
                conversation_key,
                delivery: TurnDelivery::None,
                initiator_user_id: parent.turn.initiator_user_id,
                task_id: Some(task.id),
            },
            background: true,
            isolated: false,
            subscription_id: None,
            actor_id: format!("task:{}", task.id),
            memory_actor_id: parent.memory_actor_id.clone(),
            instruction: None,
            finished_batch_id: None,
        };
        let requested = self.events.emit(request.caused_by(&asked)).await?;
        queries::update_started_task(self.events.db(), task.id, requested.id).await
    }

    async fn finish(&self, batch: &TaskBatch) -> Result {
        let follow_up = match self.events.get_as::<BotTurnRequested>(batch.request_id).await? {
            Some(parent) => {
                let request =
                    BotTurnRequested { finished_batch_id: Some(batch.id), ..parent.body().as_ref().clone() };
                Some(self.events.emit(request.caused_by(parent.envelope())).await?.id)
            }
            None => None,
        };
        queries::update_finished_batch(self.events.db(), batch.id, follow_up).await
    }
}

fn read(outcome: &TurnOutcome) -> TaskOutcome<'_> {
    let (status, result, usage) = match outcome {
        TurnOutcome::Completed(turn) => (TaskStatus::Completed, turn.text.as_str(), turn.usage),
        TurnOutcome::Failed(turn) => (TaskStatus::Failed, turn.reason.as_str(), turn.usage),
        TurnOutcome::Skipped(turn) => (TaskStatus::Failed, turn.reason.into(), None),
    };
    TaskOutcome { status, result, cost_usd: usage.and_then(|usage| usage.cost_usd) }
}

fn result_of(task: &BotTask) -> &str {
    let result = task.result.as_deref().filter(|result| !result.trim().is_empty());
    let missing = if task.status == TaskStatus::Skipped { OVER_BUDGET } else { NO_ANSWER };
    result.unwrap_or(missing)
}

fn fair_length(tasks: &[BotTask], total: usize) -> usize {
    let mut lengths: Vec<_> = tasks.iter().map(|task| result_of(task).len()).collect();
    lengths.sort_unstable();

    let mut left = total;

    for (index, length) in lengths.iter().enumerate() {
        let share = left / (lengths.len() - index);

        if *length > share {
            return share;
        }

        left -= length;
    }

    total
}

fn shortened(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }

    format!("{}{CUT}", &text[..text.floor_char_boundary(limit)])
}
