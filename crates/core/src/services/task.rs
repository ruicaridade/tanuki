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
use crate::queries::{
    control as controls, session as sessions, task as queries, team as teams, team_thread as threads,
};
use crate::services::control::ControlService;
use crate::services::team::{ReachableTeam, TeamService};
use crate::services::turn_runner::session_id;

const ROUNDS: i32 = 10;
const RESULTS_LENGTH: usize = 120_000;
const SHOWN_TEXT: usize = 300;
const CUT: &str = "\n[The rest was cut]";
const NO_ANSWER: &str = "It ended without an answer.";
const OVER_BUDGET: &str = "It never started, because the tasks reached their spending limit.";
const NEXT: &str = "The tasks are running. Tell the person in a sentence what you started, then end your \
    turn. The results start your next turn in this conversation.";
const ASKED: &str = "The question is on its way. Say in a sentence what you asked, then end your turn. Your \
    task stays open, and the answer starts your next turn here.";

text!(pub TaskText(1..=4000, trim));
text!(pub Expectation(1..=2000, trim));
text!(pub SkipReason(1..=300, trim));
text!(pub QuestionText(1..=4000, trim));

#[derive(Debug, thiserror::Error, Failure)]
pub enum TaskError {
    #[error("You can hand out tasks only in a conversation where your reply is posted")]
    #[failure(status = CONFLICT, name = "TasksUnavailableError")]
    Unavailable,
    #[error(
        "One request can use at most {limit} tasks, and {used} of them are used. Every check and every \
        teammate's question counts as a task"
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
    #[error("You can ask a teammate only while you work on a task for your team")]
    #[failure(status = CONFLICT, name = "QuestionUnavailableError")]
    QuestionUnavailable,
    #[error(
        "You already asked a question in this turn. End your turn, and ask the next one after the answer"
    )]
    #[failure(status = CONFLICT, name = "QuestionPendingError")]
    QuestionPending,
    #[error(
        "{name} is already waiting for your answer, so it can't answer you. End your turn with the question as \
        your reply instead"
    )]
    #[failure(status = CONFLICT, name = "TeammateWaitingError")]
    TeammateWaiting { name: String },
    #[error("the message that started this turn is gone")]
    #[failure(permanent)]
    MessageMissing,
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
    #[schemars(description = "The member that asked, when this is a question between members")]
    pub asked_by: Option<String>,
}

#[schema]
pub struct TaskBatchDetail {
    pub tasks: usize,
    pub checks: usize,
    pub at_once: u16,
    pub copies_can_change_things: bool,
    pub next: String,
}

#[schema]
pub struct AskedQuestion {
    pub bot: String,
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
            parent_task_id: None,
        };

        if batch.round > ROUNDS {
            return Err(TaskError::TooManyRounds.into());
        }

        queries::create_batch(db, &batch).await?;
        queries::create_tasks(db, batch.id, &tasks).await?;
        self.advance(context.bot.id, &limits).await?;

        Ok(TaskBatchDetail {
            tasks: drafts.len(),
            checks,
            at_once: limits.at_once,
            copies_can_change_things: limits.allow_changes,
            next: NEXT.to_owned(),
        })
    }

    pub async fn ask(&self, context: &ToolContext, name: &str, question: &str) -> Result<AskedQuestion> {
        let db = self.events.db();
        let cause = context.events.cause().and_then(|cause| cause.on::<BotTurnRequested>());
        let (request, task_id) = cause
            .and_then(|request| request.turn.task_id.map(|task_id| (request, task_id)))
            .ok_or(TaskError::QuestionUnavailable)?;
        let batch = queries::find_task_batch(db, task_id).await?.ok_or(TaskError::QuestionUnavailable)?;
        let team_id = batch.team_id.ok_or(TaskError::QuestionUnavailable)?;
        let limits = controls::get_control_for_update(db, batch.bot_id).await?.tasks();
        let task = queries::find_task(db, task_id).await?;

        if task.is_none_or(|task| task.assignee_id.is_none() || task.status != TaskStatus::Running) {
            return Err(TaskError::QuestionUnavailable.into());
        }

        if queries::exists_open_question(db, task_id).await? {
            return Err(TaskError::QuestionPending.into());
        }

        let participants = context.participants.all();
        let team = self.teams.find_shared(&context.bot, &participants, team_id).await?;
        let team = team.ok_or(TaskError::QuestionUnavailable)?;
        let teammate = team.require(name)?;
        let waiting =
            queries::list_waiting_bots(db, batch.bot_id, &batch.conversation_key, context.bot.id).await?;

        if waiting.contains(&teammate.id) {
            return Err(TaskError::TeammateWaiting { name: teammate.name.clone() }.into());
        }

        let used = queries::count_origin_tasks(db, batch.bot_id, batch.origin_event_id).await?;

        if used >= limits.per_request.into() {
            return Err(TaskError::TooMany { limit: limits.per_request, used }.into());
        }

        let asked = TaskBatch {
            id: Uuid::now_v7(),
            request_id: request.id(),
            participants: Json(participants),
            parent_task_id: Some(task_id),
            ..batch
        };
        let task = TaskCreate {
            id: Uuid::now_v7(),
            assignee_id: Some(teammate.id),
            text: question.to_owned(),
            checks: None,
            unchecked_reason: None,
        };
        queries::create_batch(db, &asked).await?;
        queries::create_tasks(db, asked.id, &[task]).await?;
        self.advance(asked.bot_id, &limits).await?;

        Ok(AskedQuestion { bot: teammate.name.clone(), next: ASKED.to_owned() })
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

        let completed = matches!(outcome, TurnOutcome::Completed(_));
        let mut read = read(outcome);

        if completed && queries::exists_open_question(db, task_id).await? {
            read = TaskOutcome { status: TaskStatus::Waiting, result: None, ..read };
        }

        if !queries::update_running_task(db, task_id, read).await? {
            return Ok(());
        }

        if !completed {
            queries::update_unneeded_check(db, task_id).await?;

            for question in queries::list_open_questions(db, task_id).await? {
                self.close(&question, None).await?;
            }
        }

        self.advance(bot_id, &control.tasks()).await
    }

    pub async fn stop(&self, bot: &Bot, user: Option<&User>, conversation_key: &str) -> Result<bool> {
        let db = self.events.db();
        controls::get_control_for_update(db, bot.id).await?;

        let batches = queries::list_open_batches(db, bot.id, conversation_key).await?;

        for batch in &batches {
            self.close(batch, user).await?;
        }

        let ended = [BotTurnCompleted::NAME, BotTurnFailed::NAME];
        let requests: BTreeSet<_> = batches
            .iter()
            .filter(|batch| batch.parent_task_id.is_none())
            .map(|batch| batch.request_id)
            .collect();

        for request_id in requests {
            if self.events.exists_caused(request_id, &ended).await?
                && let Some(request) = self.events.get_as::<BotTurnRequested>(request_id).await?
            {
                let stopped = request.skipped(TurnSkipReason::Stopped);
                self.events.emit(stopped.caused_by(request.envelope())).await?;
            }
        }

        let messages = threads::list_unanswered_requests(db, bot.id, conversation_key).await?;

        for request_id in &messages {
            if let Some(request) = self.events.get_as::<BotTurnRequested>(*request_id).await? {
                self.control.stop_turn(user, &request).await?;
            }
        }

        Ok(!batches.is_empty() || !messages.is_empty())
    }

    pub async fn list_running(&self, bot: &Bot, conversation_key: &str) -> Result<Vec<RunningTask>> {
        let db = self.events.db();
        let mut running = Vec::new();

        for batch in queries::list_open_batches(db, bot.id, conversation_key).await? {
            let asker = match batch.parent_task_id {
                Some(_) => self.find_asker(&batch).await?,
                None => None,
            };

            for task in queries::list_tasks(db, batch.id).await? {
                running.push(RunningTask {
                    bot: self.find_assignee(&task).await?.map(|bot| bot.name),
                    text: shortened(&task.text, SHOWN_TEXT),
                    is_check: task.checks.is_some(),
                    asked_by: asker.as_ref().map(|bot| bot.name.clone()),
                    status: task.status,
                });
            }
        }

        Ok(running)
    }

    pub async fn participants(&self, request: &BotTurnRequested) -> Result<Vec<Option<Uuid>>> {
        let db = self.events.db();

        if let Some(message_id) = request.team_message_id {
            let message = self.events.get_as::<TeamMessageReceived>(message_id).await?;
            let message = message.ok_or(TaskError::MessageMissing)?;
            return threads::list_people(db, message.bot_id, &message.conversation_key).await;
        }

        let batch = match (request.turn.task_id, request.finished_batch_id) {
            (Some(task_id), _) => queries::find_task_batch(db, task_id).await?,
            (None, Some(batch_id)) => queries::find_batch(db, batch_id).await?,
            (None, None) => None,
        };

        match batch {
            Some(batch) => self.people(&batch).await,
            None => threads::list_writers(db, request.turn.bot_id, &request.turn.conversation_key).await,
        }
    }

    async fn people(&self, batch: &TaskBatch) -> Result<Vec<Option<Uuid>>> {
        let writers = threads::list_writers(self.events.db(), batch.bot_id, &batch.conversation_key).await?;
        let people: BTreeSet<_> = batch.participants.iter().copied().chain(writers).collect();
        Ok(people.into_iter().collect())
    }

    pub async fn limit(&self, bot: &Bot, request: &BotTurnRequested) -> Result<Option<ToolLimit>> {
        let db = self.events.db();
        let Some(task_id) = request.turn.task_id else {
            let teammate = request.team_message_id.is_some() && request.turn.delivery == TurnDelivery::None;
            return Ok(teammate.then_some(ToolLimit::Teammate));
        };
        let task = queries::find_task(db, task_id).await?;

        if let Some(task) = task {
            if task.assignee_id.is_some() {
                return Ok(Some(ToolLimit::Teammate));
            }

            if task.checks.is_some() {
                return Ok(Some(ToolLimit::Task { changes: false }));
            }
        }

        let control = controls::find_control(db, bot.id).await?;
        let changes = control.is_some_and(|control| control.tasks().allow_changes);
        Ok(Some(ToolLimit::Task { changes }))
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

        let Some(asker) = self.find_asker(&batch).await? else {
            return Ok(None);
        };

        for user_id in self.people(&batch).await? {
            if !self.access.allows(bot, user_id, BotAccessLevel::Use).await? {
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
        let prompt = match batch.parent_task_id {
            Some(_) => "question.md.j2",
            None if is_check => "check.md.j2",
            None => "team_task.md.j2",
        };
        PROMPTS.render(prompt, details).map(Some)
    }

    pub async fn introduce_teammates(&self, context: &ToolContext) -> Result<Option<String>> {
        let db = self.events.db();
        let cause = context.events.cause().and_then(|cause| cause.on::<BotTurnRequested>());
        let batch = match cause.and_then(|request| request.turn.task_id) {
            Some(task_id) => queries::find_task_batch(db, task_id).await?,
            None => None,
        };
        let Some((batch, team_id)) = batch.and_then(|batch| batch.team_id.map(|team_id| (batch, team_id)))
        else {
            return Ok(None);
        };
        let participants = context.participants.all();
        let Some(team) = self.teams.find_shared(&context.bot, &participants, team_id).await? else {
            return Ok(None);
        };

        let waiting =
            queries::list_waiting_bots(db, batch.bot_id, &batch.conversation_key, context.bot.id).await?;
        let teammates: Vec<_> = team
            .teammates
            .iter()
            .filter(|(bot, _)| !waiting.contains(&bot.id))
            .map(|(bot, role)| json!({ "bot": bot.name, "display_name": bot.display_name, "role": role }))
            .collect();

        if teammates.is_empty() {
            return Ok(None);
        }

        PROMPTS.render("teammates.md.j2", json!({ "teammates": teammates })).map(Some)
    }

    pub async fn report(&self, batch_id: Uuid) -> Result<String> {
        let db = self.events.db();
        let tasks = queries::list_tasks(db, batch_id).await?;
        let batch = queries::find_batch(db, batch_id).await?;

        if let Some(parent_id) = batch.and_then(|batch| batch.parent_task_id) {
            return self.report_answer(parent_id, &tasks).await;
        }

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

    async fn report_answer(&self, parent_id: Uuid, tasks: &[BotTask]) -> Result<String> {
        let parent = queries::find_task(self.events.db(), parent_id).await?;
        let mut answers = Vec::new();

        for task in tasks {
            answers.push(json!({
                "bot": self.find_assignee(task).await?.map(|bot| bot.name),
                "status": task.status,
                "question": task.text,
                "answer": shortened(result_of(task), RESULTS_LENGTH),
            }));
        }

        let is_check = parent.as_ref().is_some_and(|task| task.checks.is_some());
        let task = parent.filter(|_| !is_check).map(|task| task.text);
        PROMPTS.render("answer.md.j2", json!({ "task": task, "answers": answers }))
    }

    async fn find_asker(&self, batch: &TaskBatch) -> Result<Option<Bot>> {
        let parent = match batch.parent_task_id {
            Some(task_id) => queries::find_task(self.events.db(), task_id).await?,
            None => None,
        };
        self.bots.find(parent.and_then(|task| task.assignee_id).unwrap_or(batch.bot_id)).await
    }

    async fn close(&self, batch: &TaskBatch, user: Option<&User>) -> Result {
        let db = self.events.db();

        for request_id in queries::list_running_requests(db, batch.id).await? {
            if let Some(request) = self.events.get_as::<BotTurnRequested>(request_id).await? {
                self.control.stop_turn(user, &request).await?;
            }
        }

        queries::update_stopped_tasks(db, batch.id).await?;
        queries::update_finished_batch(db, batch.id, None).await
    }

    async fn find_assignee(&self, task: &BotTask) -> Result<Option<Bot>> {
        match task.assignee_id {
            Some(assignee_id) => self.bots.find(assignee_id).await,
            None => Ok(None),
        }
    }

    async fn advance(&self, bot_id: Uuid, limits: &TaskLimits) -> Result {
        let db = self.events.db();
        queries::update_unaffordable_tasks(db, bot_id, limits.budget_usd).await?;

        let running = queries::count_running_tasks(db, bot_id).await?;
        let mut free = (i64::from(limits.at_once) - running).max(0);

        for batch in queries::list_settled_batches(db, bot_id).await? {
            match batch.parent_task_id {
                None => {
                    self.finish(&batch).await?;
                }
                Some(task_id) if free > 0 => {
                    if let Some(request_id) = self.finish(&batch).await? {
                        queries::update_started_task(db, task_id, request_id).await?;
                        free -= 1;
                    }
                }
                Some(_) => {}
            }
        }

        for task in queries::list_queued_tasks(db, bot_id, free).await? {
            if let Some(batch) = queries::find_batch(db, task.batch_id).await?
                && let Some(request) = self.events.get_as::<BotTurnRequested>(batch.request_id).await?
            {
                self.start(&batch, &request, task).await?;
            }
        }

        Ok(())
    }

    async fn start(&self, batch: &TaskBatch, parent: &On<BotTurnRequested>, task: BotTask) -> Result {
        let asker = &parent.turn;
        let (bot_id, conversation_key) = match task.assignee_id {
            Some(assignee_id) => {
                (assignee_id, teammate_conversation(&batch.conversation_key, batch.bot_id, assignee_id))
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
                team_id: batch.team_id,
            },
            background: true,
            isolated: false,
            subscription_id: None,
            actor_id: format!("task:{}", task.id),
            memory_actor_id: parent.memory_actor_id.clone(),
            instruction: None,
            finished_batch_id: None,
            team_message_id: None,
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

    async fn finish(&self, batch: &TaskBatch) -> Result<Option<Uuid>> {
        let follow_up = match self.events.get_as::<BotTurnRequested>(batch.request_id).await? {
            Some(parent) => {
                let request = BotTurnRequested {
                    finished_batch_id: Some(batch.id),
                    team_message_id: None,
                    ..parent.body().as_ref().clone()
                };
                Some(self.events.emit(request.caused_by(parent.envelope())).await?.id)
            }
            None => None,
        };
        queries::update_finished_batch(self.events.db(), batch.id, follow_up).await?;
        Ok(follow_up)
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
        Ok(Some(team.require(name)?.id))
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
    TaskOutcome { status, result: Some(result), cost_usd: usage.and_then(|usage| usage.cost_usd) }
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

pub fn teammate_conversation(conversation_key: &str, leader_id: Uuid, bot_id: Uuid) -> String {
    format!("{conversation_key}:{leader_id}:bot:{bot_id}")
}

pub fn shortened(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }

    format!("{}{CUT}", &text[..text.floor_char_boundary(limit)])
}
