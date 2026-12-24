use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader, stdin};
use tokio::time::sleep;
use tracing::warn;
use uuid::Uuid;

use crate::client::{PendingApproval, ReachableBot, Reply, ReplyStatus, TanukiClient};
use crate::editor::Editor;
use crate::errors::{AdapterError, Result};
use crate::narration::Narration;
use crate::prompt::write_message;
use crate::protocol::{
    AgentCapabilities, AgentInfo, Choice, ConfigOption, Incoming, Introduction, OptionChange,
    PermissionAnswer, PermissionOption, PermissionOutcome, PermissionRequest, Prompt, PromptCapabilities,
    PromptEnd, SessionOptions, SessionReference, StopReason, Text, ToolCall, ToolContent, VERSION,
};
use crate::sessions::{Session, Sessions};

const BOT_OPTION: &str = "bot";
const APPROVE: &str = "approve";
const REFUSE: &str = "refuse";
const APPROVAL_INTERVAL: Duration = Duration::from_secs(10);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(700);
const STOPPED: &str = "stopped";
const RETRY_INTERVAL: Duration = Duration::from_secs(5);
const RETRIES: u32 = 60;

pub struct Agent {
    client: TanukiClient,
    sessions: Sessions,
    preferred: Option<String>,
}

impl Agent {
    pub fn new(client: TanukiClient, sessions: Sessions, preferred: Option<String>) -> Arc<Self> {
        Arc::new(Self { client, sessions, preferred })
    }

    pub async fn serve(self: Arc<Self>) -> Result<()> {
        let editor = Arc::new(Editor::new());
        let mut lines = BufReader::new(stdin()).lines();

        while let Some(line) = lines.next_line().await.map_err(AdapterError::Input)? {
            match serde_json::from_str::<Incoming>(&line) {
                Ok(incoming) => self.receive(&editor, incoming),
                Err(error) => warn!(%error, "ignored a line that isn't JSON-RPC"),
            }
        }

        Ok(())
    }

    fn receive(self: &Arc<Self>, editor: &Arc<Editor>, mut incoming: Incoming) {
        let Some(method) = incoming.method.take() else {
            return editor.settle(incoming);
        };

        let Some(id) = incoming.id else {
            if let ("session/cancel", Ok(session)) = (&*method, read::<SessionReference>(incoming.params)) {
                self.sessions.cancel(&session.session_id);
            }
            return;
        };

        let session = self.sessions.find(incoming.params.get("sessionId"));
        let (agent, editor) = (self.clone(), editor.clone());
        tokio::spawn(async move {
            let answer = agent.handle(&editor, &method, incoming.params, session).await;
            editor.answer(id, answer);
        });
    }

    async fn handle(
        &self,
        editor: &Editor,
        method: &str,
        params: Value,
        session: Option<Session>,
    ) -> Result<Value> {
        match method {
            "initialize" => write(introduce()),
            "session/new" => write(self.create_session().await?),
            "session/resume" => write(self.resume_session(read(params)?).await?),
            "session/set_config_option" => write(self.choose_bot(read(params)?).await?),
            "session/prompt" => write(self.answer(editor, session, read(params)?).await?),
            _ => Err(AdapterError::UnknownMethod(method.to_owned())),
        }
    }

    async fn create_session(&self) -> Result<SessionOptions> {
        let bots = self.client.list_bots().await?;
        let bot = self.first_choice(&bots)?.name.clone();
        let config_options = [bot_option(&bot, bots)];
        Ok(SessionOptions { session_id: Some(self.sessions.create(bot)), config_options })
    }

    async fn resume_session(&self, session: SessionReference) -> Result<SessionOptions> {
        let bot = self.sessions.recall(&session.session_id)?;
        let config_options = [bot_option(&bot, self.client.list_bots().await?)];

        self.sessions.open(&session.session_id, bot);
        Ok(SessionOptions { session_id: None, config_options })
    }

    async fn choose_bot(&self, change: OptionChange) -> Result<SessionOptions> {
        let (BOT_OPTION, Value::String(name)) = (&*change.config_id, change.value) else {
            return Err(AdapterError::UnknownOption(change.config_id));
        };

        let bots = self.client.list_bots().await?;
        if !bots.iter().any(|bot| bot.name == name) {
            return Err(AdapterError::UnknownBot(name));
        }

        self.sessions.choose_bot(&change.session_id, &name)?;
        Ok(SessionOptions { session_id: None, config_options: [bot_option(&name, bots)] })
    }

    async fn answer(&self, editor: &Editor, session: Option<Session>, request: Prompt) -> Result<PromptEnd> {
        let id = &request.session_id;
        let Session { bot, cancellation } =
            session.ok_or_else(|| AdapterError::UnknownSession(id.clone()))?;
        let message = write_message(request.prompt)?;
        self.sessions.remember(id, &bot)?;
        let sent = self.client.message_bot(&bot, &message, id).await?;

        let message_id = sent.message_id;
        let mut narration = Narration::new(editor, id, message_id);

        let reply = tokio::select! {
            reply = self.wait_for_reply(editor, id, &bot, message_id, &mut narration) => Some(reply?),
            () = cancellation.cancelled() => None,
        };
        let Some(reply) = reply else {
            if let Err(error) = self.client.stop(&bot, message_id).await {
                warn!(%error, "couldn't stop the bot");
                narration.say(&format!("Tanuki couldn't stop {bot}, so it may still finish this."))?;
            }
            return Ok(PromptEnd { stop_reason: StopReason::Cancelled });
        };

        match reply.status {
            ReplyStatus::Skipped if reply.reason.as_deref() == Some(STOPPED) => {
                Ok(PromptEnd { stop_reason: StopReason::Cancelled })
            }
            ReplyStatus::Failed | ReplyStatus::Skipped => {
                let reason = reply.reason.unwrap_or_else(|| "no reason given".to_owned());
                Err(AdapterError::Refused(format!("{bot} didn't answer: {reason}")))
            }
            ReplyStatus::Completed | ReplyStatus::Pending => {
                narration.finish(&reply.text.unwrap_or_default())?;
                Ok(PromptEnd { stop_reason: StopReason::EndTurn })
            }
        }
    }

    async fn wait_for_reply(
        &self,
        editor: &Editor,
        id: &str,
        bot: &str,
        message_id: Uuid,
        narration: &mut Narration<'_>,
    ) -> Result<Reply> {
        let mut failures = 0;
        let mut announced = false;

        loop {
            let mut reply = match self.client.read_reply(bot, message_id).await {
                Ok(reply) => reply,
                Err(error) if error.is_temporary() && failures < RETRIES => {
                    warn!(%error, "couldn't read the reply, so trying again");
                    failures += 1;
                    sleep(RETRY_INTERVAL).await;
                    continue;
                }
                Err(AdapterError::Unreachable) => return Err(AdapterError::ReplyLost),
                Err(error) => return Err(error),
            };
            failures = 0;
            narration.follow(reply.progress.take().unwrap_or_default())?;

            if reply.status != ReplyStatus::Pending {
                return Ok(reply);
            }

            if let Some(approval) = reply.approvals.first() {
                self.settle(editor, id, bot, message_id, approval).await?;
                continue;
            }

            if reply.awaiting_approval && !announced {
                let page = reply.approval_page.as_deref().unwrap_or("Tanuki's dashboard");
                narration.say(&format!("{bot} needs your approval to continue: {page}"))?;
            }
            announced = reply.awaiting_approval;

            sleep(if reply.awaiting_approval { APPROVAL_INTERVAL } else { PROGRESS_INTERVAL }).await;
        }
    }

    async fn settle(
        &self,
        editor: &Editor,
        id: &str,
        bot: &str,
        message_id: Uuid,
        approval: &PendingApproval,
    ) -> Result<()> {
        let approved = ask(editor, id, bot, approval).await?;

        match self.client.decide(bot, message_id, approval.approval_id, approved).await {
            Ok(_) => Ok(()),
            Err(AdapterError::Refused(reason)) => {
                warn!(%reason, "the approval was already settled");
                Ok(())
            }
            Err(error) if error.is_temporary() => {
                warn!(%error, "couldn't pass on the decision, so asking again");
                sleep(RETRY_INTERVAL).await;
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn first_choice<'a>(&self, bots: &'a [ReachableBot]) -> Result<&'a ReachableBot> {
        match &self.preferred {
            Some(name) => bots
                .iter()
                .find(|bot| bot.name == *name)
                .ok_or_else(|| AdapterError::UnknownBot(name.clone())),
            None => bots.first().ok_or(AdapterError::NoBots),
        }
    }
}

fn introduce() -> Introduction {
    Introduction {
        protocol_version: VERSION,
        agent_info: AgentInfo { name: "tanuki", title: "Tanuki", version: env!("CARGO_PKG_VERSION") },
        agent_capabilities: AgentCapabilities {
            prompt_capabilities: PromptCapabilities { embedded_context: true, ..Default::default() },
            ..Default::default()
        },
        auth_methods: [],
    }
}

fn bot_option(current: &str, bots: Vec<ReachableBot>) -> ConfigOption {
    let choice =
        |bot: ReachableBot| Choice { value: bot.name, name: bot.display_name, description: bot.description };

    ConfigOption {
        id: BOT_OPTION,
        name: "Bot",
        category: "model",
        kind: "select",
        current_value: current.to_owned(),
        options: bots.into_iter().map(choice).collect(),
    }
}

async fn ask(editor: &Editor, id: &str, bot: &str, approval: &PendingApproval) -> Result<bool> {
    let asking = approval.bot_display_name.as_deref().unwrap_or(bot);
    let request = PermissionRequest {
        session_id: id,
        tool_call: ToolCall {
            tool_call_id: approval.approval_id.to_string(),
            title: format!("{asking}: {}", approval.tool),
            status: "pending",
            content: [ToolContent { content: Text { text: approval.arguments.clone() } }],
        },
        options: [
            PermissionOption { option_id: APPROVE, name: "Approve", kind: "allow_once" },
            PermissionOption { option_id: REFUSE, name: "Refuse", kind: "reject_once" },
        ],
    };

    let answer: PermissionAnswer = editor.ask("session/request_permission", request).await?;
    match answer.outcome {
        PermissionOutcome::Selected { option_id } => Ok(option_id == APPROVE),
        PermissionOutcome::Cancelled => Err(AdapterError::Undecided),
    }
}

fn read<T: DeserializeOwned>(params: Value) -> Result<T> {
    serde_json::from_value(params).map_err(AdapterError::Malformed)
}

fn write(answer: impl Serialize) -> Result<Value> {
    serde_json::to_value(answer).map_err(AdapterError::Malformed)
}
