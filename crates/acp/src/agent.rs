use std::sync::Arc;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use tokio::io::{AsyncBufReadExt, BufReader, stdin};
use tracing::warn;

use crate::client::{ReachableBot, TanukiClient};
use crate::editor::Editor;
use crate::errors::{AdapterError, Result};
use crate::prompt::write_message;
use crate::protocol::{
    AgentCapabilities, AgentInfo, Capabilities, Choice, ConfigOption, Dialect, Greeting, Incoming,
    Introduction, OptionChange, OptionId, Prompt, PromptCapabilities, PromptEnd, PromptReceipt, Resumption,
    SessionList, SessionOptions, SessionReference, State, StopReason, Update,
};
use crate::sessions::{Place, Sessions};
use crate::turn::Turn;

const BOT_OPTION: &str = "bot";

pub struct Agent {
    client: Arc<TanukiClient>,
    editor: Arc<Editor>,
    sessions: Sessions,
    preferred: Option<String>,
}

impl Agent {
    pub fn new(client: TanukiClient, sessions: Sessions, preferred: Option<String>) -> Arc<Self> {
        let editor = Arc::new(Editor::new());
        Arc::new(Self { client: Arc::new(client), editor, sessions, preferred })
    }

    pub async fn serve(self: Arc<Self>) -> Result<()> {
        let mut lines = BufReader::new(stdin()).lines();

        while let Some(line) = lines.next_line().await.map_err(AdapterError::Input)? {
            match serde_json::from_str::<Incoming>(&line) {
                Ok(incoming) => self.receive(incoming),
                Err(error) => warn!(%error, "ignored a line that isn't JSON-RPC"),
            }
        }

        Ok(())
    }

    fn receive(self: &Arc<Self>, mut incoming: Incoming) {
        let Some(method) = incoming.method.take() else {
            return self.editor.settle(incoming);
        };

        let Some(id) = incoming.id else {
            if let ("session/cancel", Ok(session)) = (&*method, read::<SessionReference>(incoming.params)) {
                self.sessions.cancel(&session.session_id);
            }
            return;
        };

        let agent = self.clone();

        if method == "session/prompt" {
            let place = self.sessions.queue(incoming.params.get("sessionId"));
            tokio::spawn(async move { agent.take_prompt(id, incoming.params, place).await });
            return;
        }

        tokio::spawn(async move {
            let answer = agent.handle(&method, incoming.params).await;
            agent.editor.answer(id, answer);
        });
    }

    async fn handle(&self, method: &str, params: Value) -> Result<Value> {
        match method {
            "initialize" => write(self.introduce(&read(params)?)),
            "session/new" => write(self.create_session().await?),
            "session/resume" => write(self.resume_session(read(params)?).await?),
            "session/set_config_option" => write(self.choose_bot(read(params)?).await?),
            "session/list" => write(SessionList::default()),
            "session/close" => {
                let session: SessionReference = read(params)?;
                self.sessions.close(&session.session_id).await;
                Ok(Value::Object(Map::new()))
            }
            _ => Err(AdapterError::UnknownMethod(method.to_owned())),
        }
    }

    fn introduce(&self, greeting: &Greeting) -> Introduction {
        let dialect = Dialect::negotiate(greeting.protocol_version);
        let info = AgentInfo { name: "tanuki", title: "Tanuki", version: env!("CARGO_PKG_VERSION") };
        self.editor.speak(dialect);

        match dialect {
            Dialect::First => Introduction::First {
                protocol_version: 1,
                agent_info: info,
                agent_capabilities: AgentCapabilities {
                    prompt_capabilities: PromptCapabilities { embedded_context: true, ..Default::default() },
                    ..Default::default()
                },
                auth_methods: [],
            },
            Dialect::Second => Introduction::Second {
                protocol_version: 2,
                info,
                capabilities: Capabilities::default(),
                auth_methods: [],
            },
        }
    }

    async fn create_session(&self) -> Result<SessionOptions> {
        let bots = self.client.list_bots().await?;
        let bot = self.first_choice(&bots)?.name.clone();
        let config_options = [self.bot_option(&bot, bots)];
        Ok(SessionOptions { session_id: Some(self.sessions.create(bot)), config_options })
    }

    async fn resume_session(&self, session: Resumption) -> Result<SessionOptions> {
        let Resumption { session_id, replay_from } = session;
        let bot = self.sessions.recall(&session_id)?;
        let config_options = [self.bot_option(&bot, self.client.list_bots().await?)];
        self.sessions.open(&session_id, bot);

        if self.editor.dialect() == Dialect::Second {
            if replay_from.is_some() {
                self.editor.update(&session_id, Update::ReplayComplete)?;
            }

            let idle = State::Idle { stop_reason: None, error: None };
            let state = if self.sessions.is_busy(&session_id) { State::Running } else { idle };
            self.editor.update(&session_id, Update::State(state))?;
        }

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
        Ok(SessionOptions { session_id: None, config_options: [self.bot_option(&name, bots)] })
    }

    async fn take_prompt(&self, id: Value, params: Value, place: Option<Place>) {
        let content = params.get("prompt").cloned().unwrap_or_default();
        let Some(place) = place else {
            let unknown = params.get("sessionId").and_then(Value::as_str).unwrap_or_default().to_owned();
            return self.editor.answer(id, Err(AdapterError::UnknownSession(unknown)));
        };

        tokio::select! {
            biased;
            () = place.cancellation.cancelled() => {
                self.drop_prompt(id);
                return place.previous.cancelled().await;
            }
            () = place.previous.cancelled() => {}
        }

        let turn = match self.send(&place, params).await {
            Ok(turn) => turn,
            Err(error) => return self.editor.answer(id, Err(error)),
        };

        if self.editor.dialect() == Dialect::First {
            let ended = turn.run(&place.cancellation).await;
            let answer = ended.and_then(|stop_reason| write(PromptEnd { stop_reason }));
            return self.editor.answer(id, answer);
        }

        let message_id = turn.message_id();
        self.editor.answer(id, write(PromptReceipt { message_id }));

        let echo = self.editor.update(&place.session_id, Update::UserMessage { message_id, content });
        let ended = match echo {
            Ok(()) => turn.run(&place.cancellation).await,
            Err(error) => Err(error),
        };

        if let Err(error) = ended {
            warn!(%error, "a prompt ended without an answer");
        }
    }

    fn drop_prompt(&self, id: Value) {
        let answer = match self.editor.dialect() {
            Dialect::First => write(PromptEnd { stop_reason: StopReason::Cancelled }),
            Dialect::Second => Err(AdapterError::Dropped),
        };
        self.editor.answer(id, answer);
    }

    async fn send(&self, place: &Place, params: Value) -> Result<Turn> {
        let Place { session_id, bot, .. } = place;
        let message = write_message(read::<Prompt>(params)?.prompt)?;
        self.sessions.remember(session_id, bot)?;

        let sent = self.client.message_bot(bot, &message, session_id).await?;
        let (client, editor) = (self.client.clone(), self.editor.clone());
        Ok(Turn::new(client, editor, session_id.clone(), bot.clone(), sent.message_id))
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

    fn bot_option(&self, current: &str, bots: Vec<ReachableBot>) -> ConfigOption {
        let choice = |bot: ReachableBot| Choice {
            value: bot.name,
            name: bot.display_name,
            description: bot.description,
        };

        ConfigOption {
            id: match self.editor.dialect() {
                Dialect::First => OptionId::Id(BOT_OPTION),
                Dialect::Second => OptionId::ConfigId(BOT_OPTION),
            },
            name: "Bot",
            category: "model",
            kind: "select",
            current_value: current.to_owned(),
            options: bots.into_iter().map(choice).collect(),
        }
    }
}

fn read<T: DeserializeOwned>(params: Value) -> Result<T> {
    serde_json::from_value(params).map_err(AdapterError::Malformed)
}

fn write(answer: impl Serialize) -> Result<Value> {
    serde_json::to_value(answer).map_err(AdapterError::Malformed)
}
