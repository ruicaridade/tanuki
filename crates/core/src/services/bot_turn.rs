use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tanuki::Result;
use tanuki::checkpoints::Journal;
use tanuki::context::Context;
use tanuki::db::Db;
use tanuki::error::Failure;
use tanuki::event::On;
use tanuki::events::{BotMessageRequested, MessageDestination};
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::models::Bot;
use tanuki::plugin::{CatalogEntry, ComputerUse};
use tanuki::protocol::{HarnessMessage, HarnessResult, MessagePart, MessageRole, TurnUsage};
use tanuki::schema::channel::address;
use tanuki::schema::turn::{TurnInput, TurnReply};
use tanuki::scope::{Dep, Service};
use tanuki::services::{Computer, ConnectionResolver, Models};
use tanuki::tool::ToolContext;
use tanuki::turn::{ControlStopped, HarnessTurn, Steer, UsageLedger};
use uuid::Uuid;

use crate::mcp::{ToolLimit, Toolbox, TurnToolServer};
use crate::policy::TurnControl;
use crate::prompts::PROMPTS;
use crate::queries::session as sessions;
use crate::queries::session::SessionContext;
use crate::queries::task as tasks;
use crate::services::bot_skill::BotSkillService;
use crate::services::message::{MessageService, SEND_MESSAGE};
use crate::services::task::TaskService;
use crate::services::team::TeamService;
use crate::tools::TurnTools;
use crate::turns;
use crate::turns::Addressed;

const DELEGATE_TASKS: &str = "delegate_tasks";
const OPEN_TEAM: &str = "open_team";
const ASK_TEAMMATE: &str = "ask_teammate";
const NO_COMPUTERS: &str = "I can't work because this deployment has no computers for bots";
const NO_MODEL: &str =
    "I have no model to think with yet. A Tanuki admin can add one under Models in the dashboard";
const UNSENT: &str = "unsent";
const UNANSWERED: Reminder = Reminder {
    nudge: "This is from Tanuki, not from a person. You ended your turn without sending a message here, so \
        nobody has seen an answer from you. What you wrote is private. If someone is waiting for an answer, \
        send it now with send_message and set end_turn. If nobody needs one, call send_message with nothing \
        but end_turn.",
    notice: "I finished, but I didn't write an answer. Please ask me again if you still need one.",
};
const UNFINISHED: Reminder = Reminder {
    nudge: "This is from Tanuki, not from a person. You ended your turn, but none of your messages had end_turn \
        set. What you wrote after them is private. If people still miss something, such as a result, send it \
        now with send_message and set end_turn. If they have everything, call send_message with nothing but \
        end_turn, and don't repeat what you sent.",
    notice: "I finished, but I may not have sent you everything. Please ask me if something is missing.",
};
const ISOLATED_REQUESTS: NonZeroU32 = NonZeroU32::MIN;

struct Reminder {
    nudge: &'static str,
    notice: &'static str,
}

impl Reminder {
    fn after(answers: usize) -> &'static Self {
        if answers == 0 { &UNANSWERED } else { &UNFINISHED }
    }
}

#[derive(Debug, thiserror::Error, Failure)]
pub enum TurnError {
    #[error("the bot couldn't finish its turn: {reason}")]
    #[failure(name = "BotTurnError")]
    Incomplete { reason: &'static str },
    #[error("the bot couldn't finish its turn: The model did not return valid structured output.")]
    #[failure(name = "StructuredOutputError")]
    StructuredOutput { usage: TurnUsage },
}

#[derive(Debug, thiserror::Error, Failure)]
pub enum SessionError {
    #[error("session '{session_id}' belongs to another bot or person")]
    #[failure(status = CONFLICT, name = "SessionConflictError")]
    Conflict { session_id: String },
    #[error("This session uses another runtime. Start a new session to change runtimes.")]
    #[failure(status = CONFLICT, name = "SessionHarnessConflictError")]
    Runtime,
    #[error("no message {message_id} was sent to this bot by you")]
    #[failure(status = NOT_FOUND, name = "BotMessageNotFoundError")]
    MessageNotFound { message_id: Uuid },
}

pub struct TurnRequest {
    pub context: ToolContext,
    pub input: TurnInput,
    pub limit: Option<ToolLimit>,
    pub journal: Arc<Journal>,
    pub control: Arc<TurnControl>,
    pub addressed: Addressed,
}

#[derive(Service)]
pub struct BotTurnService {
    db: Db,
    context: Dep<Context>,
    tools: Dep<TurnTools>,
    connections: Dep<dyn ConnectionResolver>,
    skills: Dep<BotSkillService>,
    teams: Dep<TeamService>,
    tasks: Dep<TaskService>,
    messages: Dep<MessageService>,
    models: Dep<dyn Models>,
}

impl BotTurnService {
    pub async fn take_isolated_turn(&self, request: TurnRequest) -> Result<TurnReply> {
        let model = match &request.input.model_id {
            Some(model_id) => self.models.catalog().await?.get(model_id)?.clone(),
            None => self.find_model(&request.context.bot).await?,
        };
        let toolbox = self.tools.empty(request.context.clone());
        let computer = self.open_computer(&request, &model)?;
        let turn = HarnessTurn {
            computer,
            instructions: request.input.context.clone(),
            request_limit: ISOLATED_REQUESTS,
            isolated: true,
            output: request.input.output.clone(),
            ..self.prepare(&request, model, toolbox)
        };

        let result = turns::dispatch(&turn).await?;
        Ok(TurnReply::returned(result.output, result.usage))
    }

    pub async fn take_turn(&self, request: TurnRequest, steer: Steer) -> Result<TurnReply> {
        let context = &request.context;
        let model = self.find_model(&context.bot).await?;
        let session = self.open_session(context, &model).await?;
        let connected = self.connections.unsealed(&context.bot).await?;
        let library = self.skills.library(&context.bot).await?;
        let computer = self.open_computer(&request, &model)?;
        self.db.commit().await?;
        let (toolbox, mut opened) =
            self.tools.open(context.clone(), connected, request.limit.clone()).await?;

        let sends_messages = toolbox.find(SEND_MESSAGE).is_some();

        let answered = async {
            if toolbox.find(DELEGATE_TASKS).is_some() && toolbox.find(OPEN_TEAM).is_some() {
                opened.instructions.extend(self.teams.introduce(context).await?);
            }

            if toolbox.find(ASK_TEAMMATE).is_some() {
                opened.instructions.extend(self.tasks.introduce_teammates(context).await?);
            }

            let turn = HarnessTurn {
                computer,
                instructions: self.instruct(&request, &opened.instructions, sends_messages)?,
                steer: Some(turns::checkpointed(
                    steer,
                    request.journal.clone(),
                    context.participants.clone(),
                )),
                live: context.origin_plugin.is_none()
                    && (context.replies() || matches!(request.limit, Some(ToolLimit::Teammate))),
                state: session.map(|session| session.payload).unwrap_or_default(),
                skills: [&self.context.skills.shared, &opened.skills]
                    .into_iter()
                    .flatten()
                    .cloned()
                    .chain(library)
                    .collect(),
                prepare: opened.prepare.clone(),
                sends_messages,
                ..self.prepare(&request, model, toolbox)
            };

            self.db.commit().await?;
            let mut result = turns::dispatch(&turn).await?;

            let mut notice = None;

            if sends_messages && let Some(answers) = self.count_unfinished(&request).await? {
                let reminder = Reminder::after(answers);
                let again = turn.continued(reminder.nudge, std::mem::take(&mut result.state));
                result = followed(result, turns::dispatch(&again).await?, reminder.nudge);

                let settled =
                    self.is_settled(&request).await? || self.count_answers(&request).await? > answers;
                notice = (!settled).then(|| reminder.notice.to_owned());
            }

            self.save_session(&turn, std::mem::take(&mut result.state)).await?;

            if !sends_messages {
                opened.finish(result.messages.into()).await?;
                return Ok(TurnReply::returned(result.output, result.usage));
            }

            let sent = self.messages.list_sent(request.journal.request_id()).await?;
            opened.finish(remembered(result.messages, &sent).into()).await?;

            let answers = context.replies();
            let said: Vec<_> = sent
                .iter()
                .filter(|message| !answers || message.answered().is_some())
                .map(|message| written(message))
                .collect();
            Ok(TurnReply::sent(&said, notice, result.usage))
        };

        let answered = answered.await;
        opened.release().await;
        answered
    }

    async fn find_model(&self, bot: &Bot) -> Result<CatalogEntry> {
        let models = self.models.catalog().await?;
        let model = models.find_for(bot).ok_or_else(|| ControlStopped::new(NO_MODEL))?;

        if !model.offered {
            let reason = format!(
                "My model, {}, isn't available any more. My owner or a Tanuki admin can choose another",
                model.choice.name
            );
            return Err(ControlStopped::new(reason).into());
        }

        Ok(model.clone())
    }

    async fn count_unfinished(&self, request: &TurnRequest) -> Result<Option<usize>> {
        let journal = &request.journal;

        if let Some(answers) = journal.replay(UNSENT).and_then(|step| journal.recorded(&step)) {
            return Ok(Some(serde_json::from_str(&answers)?));
        }

        if !request.addressed.holds() || !request.context.replies() || self.is_settled(request).await? {
            return Ok(None);
        }

        let answers = self.count_answers(request).await?;
        journal.save(&journal.next_step(UNSENT)?, &serde_json::to_string(&answers)?).await?;
        Ok(Some(answers))
    }

    async fn is_settled(&self, request: &TurnRequest) -> Result<bool> {
        let request_id = request.journal.request_id();
        let ended = self.messages.has_ended(request_id).await?;
        Ok(ended || tasks::exists_request_batch(&self.db, request_id).await?)
    }

    async fn count_answers(&self, request: &TurnRequest) -> Result<usize> {
        let sent = self.messages.list_sent(request.journal.request_id()).await?;
        Ok(sent.iter().filter(|message| message.answered().is_some()).count())
    }

    fn prepare(&self, request: &TurnRequest, model: CatalogEntry, toolbox: Toolbox) -> HarnessTurn {
        let settings = &self.context.settings;
        let server = TurnToolServer {
            toolbox,
            journal: request.journal.clone(),
            control: Some(request.control.clone()),
        };

        HarnessTurn {
            context: request.context.clone(),
            computer: None,
            model,
            instructions: String::new(),
            text: request.input.text.clone(),
            journal: request.journal.clone(),
            budget: request.control.clone(),
            tools: Arc::new(server),
            timeout: Duration::from_secs(settings.turn_timeout),
            request_limit: settings.turn_request_limit,
            isolated: false,
            live: false,
            sends_messages: false,
            output: None,
            steer: None,
            state: Value::Null,
            skills: Vec::new(),
            prepare: Vec::new(),
            usage: UsageLedger::default(),
        }
    }

    fn open_computer(
        &self,
        request: &TurnRequest,
        model: &CatalogEntry,
    ) -> Result<Option<Arc<dyn Computer>>> {
        let (runtime, context) = (model.runtime(), &request.context);
        let Some(workspace) = &context.workspace else {
            return Ok(None);
        };

        let wanted = ComputerUse {
            bot_id: context.bot.id,
            turn_id: request.journal.request_id(),
            policy: runtime.minimum().and(context.bot.config.isolation),
        };
        let computers = self.context.registry.computers();
        let shared = self.context.clone().into_inner();
        let computer = computers.map(|computers| computers.open(&shared, wanted));
        let computer = computer.ok_or_else(|| ControlStopped::new(NO_COMPUTERS))?;

        workspace.open(computer.clone(), wanted);
        Ok(Some(computer))
    }

    fn instruct(&self, request: &TurnRequest, sections: &[String], replies: bool) -> Result<String> {
        let bot = &request.context.bot;

        PROMPTS.render(
            "bot.md.j2",
            json!({
                "bot": {
                    "name": bot.name,
                    "display_name": bot.display_name,
                    "description": bot.description,
                    "soul": bot.soul,
                },
                "context": request.input.context,
                "plugins": sections,
                "replies": replies,
                "computer": request.context.workspace.is_some(),
            }),
        )
    }

    async fn open_session(
        &self,
        context: &ToolContext,
        model: &CatalogEntry,
    ) -> Result<Option<SessionContext>> {
        let Some(session) = sessions::find_session(&self.db, &context.session_id).await? else {
            sessions::create_session(&self.db, context).await?;
            return Ok(None);
        };

        let same_actor = session.memory_actor_id == context.memory_actor_id;

        if session.bot_id != context.bot.id || !(same_actor || session.memory_actor_id == PUBLIC_MEMORY_ACTOR)
        {
            return Err(SessionError::Conflict { session_id: context.session_id.clone() }.into());
        }

        if !same_actor {
            sessions::update_session_actor(&self.db, context).await?;
        }

        let saved = session.context.map(|saved| saved.0);
        let runtime = model.runtime();

        if saved.as_ref().is_some_and(|saved| saved.runtime.as_deref() != Some(runtime.name())) {
            return Err(SessionError::Runtime.into());
        }

        Ok(saved.filter(|saved| saved.harness.as_deref() == runtime.session_format()))
    }

    async fn save_session(&self, turn: &HarnessTurn, payload: Value) -> Result {
        let runtime = turn.model.runtime();
        let state = SessionContext {
            runtime: Some(runtime.name().to_owned()),
            harness: runtime.session_format().map(str::to_owned),
            payload,
        };
        sessions::update_session(&self.db, &turn.context.session_id, &state).await
    }
}

fn followed(first: HarnessResult, second: HarnessResult, nudge: &str) -> HarnessResult {
    let answered = second.messages.into_iter().filter_map(|mut message| {
        message.parts.retain(|part| part.text != nudge);
        (!message.parts.is_empty()).then_some(message)
    });

    HarnessResult {
        usage: first.usage + second.usage,
        messages: first.messages.into_iter().chain(answered).collect(),
        output: second.output,
        state: second.state,
    }
}

fn remembered(messages: Vec<HarnessMessage>, sent: &[On<BotMessageRequested>]) -> Vec<HarnessMessage> {
    let kept = messages.into_iter().map(|mut message| {
        message.parts.retain(|part| part.tool.as_deref() != Some(SEND_MESSAGE));

        if message.role == MessageRole::Response {
            message.parts.retain(|part| part.tool.is_some() || !part.text.trim().is_empty());

            for part in message.parts.iter_mut().filter(|part| part.tool.is_none()) {
                *part = MessagePart::tool(UNSENT, format!("[not sent] {}", part.text));
            }
        }

        message
    });

    let kept = kept.filter(|message| !message.parts.is_empty());
    kept.chain(sent.iter().map(|message| said(message))).collect()
}

fn written(message: &BotMessageRequested) -> String {
    let files = message.files.iter().map(|file| format!("[file: {}]", file.name));
    let text = [message.text.clone()].into_iter().filter(|text| !text.is_empty()).chain(files);
    text.collect::<Vec<_>>().join("\n")
}

fn said(message: &BotMessageRequested) -> HarnessMessage {
    let text = written(message);

    match &message.destination {
        MessageDestination::Conversation(_) => HarnessMessage::text(MessageRole::Response, text),
        MessageDestination::Channel { plugin, target } => {
            let text = format!("[sent to {}] {text}", address(plugin, target));
            HarnessMessage {
                role: MessageRole::Response,
                raw: Value::String(text.clone()),
                parts: vec![MessagePart::tool(SEND_MESSAGE, text)],
            }
        }
    }
}
