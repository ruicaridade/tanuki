use std::collections::BTreeSet;

use serde_json::json;
use sqlx::types::Json;
use tanuki::prelude::*;
use tanuki::schema::control::{TaskLimits, TaskStatus};
use tanuki::services::{Access, Bots};
use tanuki::text;

use crate::mcp::ToolLimit;
use crate::prompts::PROMPTS;
use crate::queries::task::{BotTask, TaskBatch, TaskCreate, TaskOutcome};
use crate::queries::{control as controls, session as sessions, task as queries, team as teams};
use crate::services::control::ControlService;
use crate::services::team::{ReachableTeam, TeamError, TeamService};
use crate::services::turn_runner::session_id;

const ROUNDS: i32 = 10;
const RESULTS_LENGTH: usize = 120_000;
const SHOWN_TEXT: usize = 300;
const CUT: &str = "\n[The rest was cut]";
const NO_ANSWER: &str = "It ended without an answer.";
const OVER_BUDGET: &str = "It never started, because the tasks reached their spending limit.";
const NEXT: &str = "The tasks are running. Tell the person in a sentence what you started, then end your \
    turn. The results start your next turn in this conversation.";

text!(pub TaskText(1..=4000, trim));
text!(pub Expectation(1..=2000, trim));
text!(pub SkipReason(1..=300, trim));

#[derive(Debug, thiserror::Error, Failure)]
pub enum TaskError {
    #[error("You can hand out tasks only in a conversation where your reply is posted")]
    #[failure(status = CONFLICT, name = "TasksUnavailableError")]
    Unavailable,
    #[error(
        "You can hand out at most {limit} tasks for one request, and {used} of them are used. \
        Every check counts as a task"
    )]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "TooManyTasksError")]
    TooMany { limit: u16, used: i64 },
    #[error("You already handed out tasks {ROUNDS} times for this request. Finish it with what you have")]
    #[failure(status = CONFLICT, name = "TooManyTaskRoundsError")]
    TooManyRounds,
    #[error("The owner wants every task checked, so say what to expect from each one instead of skipping")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "TaskCheckRequiredError")]
    CheckRequired,
    #[error("{name} can't check its own work. Name another bot, or leave out `by` for a copy of yourself")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "OwnTaskCheckError")]
    OwnCheck { name: String },
    #[error("Say which team {name} is on in `team`, or leave the bot out for a copy of yourself")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "TaskTeamMissingError")]
    TeamMissing { name: String },
}

#[schema]
pub struct TaskDraft {
    #[schemars(description = "What to do, with everything the bot needs to know")]
    pub text: TaskText,
    #[serde(default)]
    #[schemars(description = "The handle of a member of the team, or nothing for a copy of yourself")]
    pub bot: Option<String>,
    #[garde(dive)]
    #[schemars(description = "Who checks the result against what, or why it needs no check")]
    pub check: TaskCheck,
}

#[schema]
#[serde(
    untagged,
    expecting = "a check is {\"expect\": \"what a good result looks like\", \"by\": \"a bot, or leave it out\"} with \
        at most 2000 characters, or {\"skip\": \"why it needs no check\"} with at most 300"
)]
pub enum TaskCheck {
    Wanted(#[garde(dive)] WantedCheck),
    Skipped(#[garde(dive)] SkippedCheck),
}

#[schema]
pub struct WantedCheck {
    #[schemars(description = "What a good result looks like, as points that someone else can verify")]
    pub expect: Expectation,
    #[serde(default)]
    #[schemars(
        description = "The handle of a member of the team that checks it, or nothing for a fresh copy of yourself"
    )]
    pub by: Option<String>,
}

#[schema]
pub struct SkippedCheck {
    #[schemars(description = "Why a mistake here would be cheap and easy to notice")]
    pub skip: SkipReason,
}

#[schema]
pub struct RunningTask {
    pub text: String,
    pub bot: Option<String>,
    pub status: TaskStatus,
    pub is_check: bool,
}

#[schema]
pub struct TaskBatchDetail {
    pub tasks: usize,
    pub checks: usize,
    pub at_once: u16,
    pub copies_can_change_things: bool,
    pub next: String,
}

#[derive(Service)]
pub struct TaskService {
    events: EventSink,
    control: Dep<ControlService>,
    teams: Dep<TeamService>,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
}

impl TaskService {
    pub async fn hand_out(
        &self,
        context: &ToolContext,
        team: Option<&str>,
        drafts: &[TaskDraft],
    ) -> Result<TaskBatchDetail> {
        let db = self.events.db();
        let cause = context.events.cause().and_then(|cause| cause.on::<BotTurnRequested>());
        let request = cause.filter(|_| context.replies()).ok_or(TaskError::Unavailable)?;
        let limits = controls::get_control_for_update(db, context.bot.id).await?.tasks();

        if limits.require_checks && drafts.iter().any(|draft| matches!(draft.check, TaskCheck::Skipped(_))) {
            return Err(TaskError::CheckRequired.into());
        }

        let checks = drafts.iter().filter(|draft| matches!(draft.check, TaskCheck::Wanted(_))).count();
        let used = queries::count_origin_tasks(db, context.bot.id, request.turn.origin_event_id).await?;

        if used + i64::try_from(drafts.len() + checks).unwrap_or(i64::MAX) > limits.per_request.into() {
            return Err(TaskError::TooMany { limit: limits.per_request, used }.into());
        }

        let conversation_key = &request.turn.conversation_key;
        let participants = context.participants.all();
        let team = match team {
            Some(name) => Some(self.teams.get_reachable(&context.bot, &participants, name).await?),
            None => None,
        };
        let tasks = assign(&context.bot, team.as_ref(), drafts)?;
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
            participants: Json(participants),
            round: previous.map_or(1, |batch| batch.round + 1),
            team_id: team.map(|team| team.id),
        };

        if batch.round > ROUNDS {
            return Err(TaskError::TooManyRounds.into());
        }

        queries::create_batch(db, &batch).await?;
        queries::create_tasks(db, batch.id, &tasks).await?;
        self.start_queued(context.bot.id, &limits).await?;

        Ok(TaskBatchDetail {
            tasks: drafts.len(),
            checks,
            at_once: limits.at_once,
            copies_can_change_things: limits.allow_changes,
            next: NEXT.to_owned(),
        })
    }

    pub async fn record(&self, turn: &Turn, outcome: &TurnOutcome) -> Result {
        let db = self.events.db();
        let Some(task_id) = turn.task_id else {
            return Ok(());
        };
        let Some(TaskBatch { bot_id, .. }) = queries::find_task_batch(db, task_id).await? else {
            return Ok(());
        };

        controls::create_control(db, bot_id).await?;

        let Some(control) = controls::find_control_for_update(db, bot_id).await? else {
            return Ok(());
        };

        if turn.bot_id == bot_id {
            sessions::delete_session(db, &session_id(turn)).await?;
        }

        if !queries::update_running_task(db, task_id, read(outcome)).await? {
            return Ok(());
        }

        if !matches!(outcome, TurnOutcome::Completed(_)) {
            queries::update_unneeded_check(db, task_id).await?;
        }

        self.start_queued(bot_id, &control.tasks()).await?;

        for batch in queries::list_settled_batches(db, bot_id).await? {
            self.finish(&batch).await?;
        }

        Ok(())
    }

    pub async fn stop(&self, bot: &Bot, user: Option<&User>, conversation_key: &str) -> Result<bool> {
        let db = self.events.db();
        controls::get_control_for_update(db, bot.id).await?;

        let batches = queries::list_open_batches(db, bot.id, conversation_key).await?;

        for batch in &batches {
            for request_id in queries::list_running_requests(db, batch.id).await? {
                if let Some(request) = self.events.get_as::<BotTurnRequested>(request_id).await? {
                    self.control.stop_turn(user, &request).await?;
                }
            }

            queries::update_stopped_tasks(db, batch.id).await?;
            queries::update_finished_batch(db, batch.id, None).await?;
        }

        let ended = [BotTurnCompleted::NAME, BotTurnFailed::NAME];
        let requests: BTreeSet<_> = batches.iter().map(|batch| batch.request_id).collect();

        for request_id in requests {
            if self.events.exists_caused(request_id, &ended).await?
                && let Some(request) = self.events.get_as::<BotTurnRequested>(request_id).await?
            {
                let stopped = request.skipped(TurnSkipReason::Stopped);
                self.events.emit(stopped.caused_by(request.envelope())).await?;
            }
        }

        Ok(!batches.is_empty())
    }

    pub async fn list_running(&self, bot: &Bot, conversation_key: &str) -> Result<Vec<RunningTask>> {
        let db = self.events.db();
        let mut running = Vec::new();

        for batch in queries::list_open_batches(db, bot.id, conversation_key).await? {
            for task in queries::list_tasks(db, batch.id).await? {
                running.push(RunningTask {
                    bot: self.find_assignee(&task).await?.map(|bot| bot.name),
                    text: shortened(&task.text, SHOWN_TEXT),
                    is_check: task.checks.is_some(),
                    status: task.status,
                });
            }
        }

        Ok(running)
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

    pub async fn limit(&self, bot: &Bot, task_id: Uuid) -> Result<ToolLimit> {
        let db = self.events.db();
        let task = queries::find_task(db, task_id).await?;

        if let Some(task) = task {
            if task.assignee_id.is_some() {
                return Ok(ToolLimit::Teammate);
            }

            if task.checks.is_some() {
                return Ok(ToolLimit::Task { changes: false });
            }
        }

        let control = controls::find_control(db, bot.id).await?;
        Ok(ToolLimit::Task { changes: control.is_some_and(|control| control.tasks().allow_changes) })
    }

    pub async fn introduce(&self, bot: &Bot, task_id: Uuid) -> Result<Option<String>> {
        let db = self.events.db();
        let Some(batch) = queries::find_task_batch(db, task_id).await? else {
            return Ok(None);
        };
        let control = controls::find_control(db, batch.bot_id).await?;
        let limits = control.map(|control| control.tasks()).unwrap_or_default();
        let length = RESULTS_LENGTH / usize::from(limits.per_request);

        let is_check = queries::find_task(db, task_id).await?.is_some_and(|task| task.checks.is_some());

        if batch.bot_id == bot.id {
            if is_check {
                return PROMPTS.render("check.md.j2", json!({ "length": length, "asker": null })).map(Some);
            }

            let details = json!({ "length": length, "changes": limits.allow_changes });
            return PROMPTS.render("task.md.j2", details).map(Some);
        }

        let Some(asker) = self.bots.find(batch.bot_id).await? else {
            return Ok(None);
        };

        for user_id in &batch.participants.0 {
            if !self.access.allows(bot, *user_id, BotAccessLevel::Use).await? {
                return Ok(None);
            }
        }

        let team = match batch.team_id {
            Some(team_id) => teams::find_team(db, team_id).await?,
            None => None,
        };
        let role = match &team {
            Some(team) => teams::find_role(db, team.id, bot.id).await?,
            None => None,
        };
        let details = json!({
            "length": length,
            "asker": asker.display_name,
            "team": team.filter(|_| role.is_some()).map(|team| team.name),
            "role": role,
        });
        let prompt = if is_check { "check.md.j2" } else { "team_task.md.j2" };
        PROMPTS.render(prompt, details).map(Some)
    }

    pub async fn report(&self, batch_id: Uuid) -> Result<String> {
        let tasks = queries::list_tasks(self.events.db(), batch_id).await?;
        let limit = fair_length(&tasks, RESULTS_LENGTH);
        let mut described = Vec::new();

        for task in tasks.iter().filter(|task| task.checks.is_none()) {
            let check = tasks.iter().find(|check| check.checks == Some(task.id));
            let check = match check.filter(|_| task.status == TaskStatus::Completed) {
                Some(check) => Some(json!({
                    "bot": self.find_assignee(check).await?.map(|bot| bot.name),
                    "finished": check.status == TaskStatus::Completed,
                    "expected": shortened(&check.text, SHOWN_TEXT),
                    "result": shortened(result_of(check), limit),
                })),
                None => None,
            };
            described.push(json!({
                "position": task.position,
                "bot": self.find_assignee(task).await?.map(|bot| bot.name),
                "status": task.status,
                "text": shortened(&task.text, SHOWN_TEXT),
                "result": shortened(result_of(task), limit),
                "check": check,
                "unchecked_reason": task.unchecked_reason,
            }));
        }

        PROMPTS.render("task_results.md.j2", json!({ "tasks": described }))
    }

    async fn find_assignee(&self, task: &BotTask) -> Result<Option<Bot>> {
        match task.assignee_id {
            Some(assignee_id) => self.bots.find(assignee_id).await,
            None => Ok(None),
        }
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
        let asker = &parent.turn;
        let (bot_id, conversation_key) = match task.assignee_id {
            Some(assignee_id) => {
                (assignee_id, format!("{}:{}:bot:{assignee_id}", asker.conversation_key, asker.bot_id))
            }
            None => (asker.bot_id, format!("{}:task:{}", asker.conversation_key, task.id)),
        };
        let text = self.compose(&task).await?;
        let asked = BotTaskRequested { bot_id, task_id: task.id, text };
        let asked = self.events.emit(asked.caused_by(parent.envelope())).await?;

        let request = BotTurnRequested {
            turn: Turn {
                bot_id,
                origin_event_id: asked.id,
                origin_plugin: None,
                conversation_key,
                delivery: TurnDelivery::None,
                initiator_user_id: asker.initiator_user_id,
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

    async fn compose(&self, task: &BotTask) -> Result<String> {
        let checked = match task.checks {
            Some(checked_id) => queries::find_task(self.events.db(), checked_id).await?,
            None => None,
        };
        let Some(checked) = checked else {
            return Ok(task.text.clone());
        };

        let details = json!({
            "task": checked.text,
            "expected": task.text,
            "result": shortened(result_of(&checked), RESULTS_LENGTH),
        });
        PROMPTS.render("check_request.md.j2", details)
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

fn assign(bot: &Bot, team: Option<&ReachableTeam>, drafts: &[TaskDraft]) -> Result<Vec<TaskCreate>> {
    let find = |name: &Option<String>| -> Result<Option<Uuid>> {
        let Some(name) = name.as_ref().filter(|name| **name != bot.name) else {
            return Ok(None);
        };
        let Some(team) = team else {
            return Err(TaskError::TeamMissing { name: name.clone() }.into());
        };
        let found = team.teammates.iter().find(|(teammate, _)| teammate.name == *name);
        let missing = || TeamError::NotMember { name: name.clone(), team: team.name.clone() };
        Ok(Some(found.ok_or_else(missing)?.0.id))
    };
    let mut tasks = Vec::new();
    let mut checks = Vec::new();

    for draft in drafts {
        let mut task = TaskCreate {
            id: Uuid::now_v7(),
            assignee_id: find(&draft.bot)?,
            text: draft.text.to_string(),
            checks: None,
            unchecked_reason: None,
        };

        match &draft.check {
            TaskCheck::Wanted(check) => {
                let assignee_id = find(&check.by)?;

                if let Some(name) = check.by.as_ref().filter(|_| assignee_id.is_some())
                    && assignee_id == task.assignee_id
                {
                    return Err(TaskError::OwnCheck { name: name.clone() }.into());
                }

                checks.push(TaskCreate {
                    id: Uuid::now_v7(),
                    assignee_id,
                    text: check.expect.to_string(),
                    checks: Some(task.id),
                    unchecked_reason: None,
                });
            }
            TaskCheck::Skipped(check) => task.unchecked_reason = Some(check.skip.to_string()),
        }

        tasks.push(task);
    }

    tasks.append(&mut checks);
    Ok(tasks)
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
