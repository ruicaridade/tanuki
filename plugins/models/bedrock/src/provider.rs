use aws_config::SdkConfig;
use rig_bedrock::client::BedrockRuntime;
use rig_bedrock::completion::Converse;
use rig_core::catalog::ModelFacts;
use rig_core::completion::CacheRetention;
use rig_core::driver::Model;
use serde::Deserialize;
use serde_json::{Map, Value};
use tanuki_provider::{
    ChatModel, Checkpoint, ModelChoice, ModelError, ModelRequest, Provider, Session, SetupError,
    UNKNOWN_CONTEXT_WINDOW, async_trait,
};

use crate::chat::ConverseChat;
use crate::choices::BedrockChoice;
use crate::listing::list;
use crate::python_sessions;
use crate::settings::{BedrockSettings, SettingsError, aws_configuration};
use crate::thinking::drop_outdated_thinking;
use tanuki_rig::effort;

const PRICES: &str = "aws";
const UNCACHED: &str = "amazon.nova-micro-v1:0";

pub struct Bedrock {
    runtime: BedrockRuntime,
    choices: Vec<BedrockChoice>,
    listed: Vec<ModelChoice>,
}

impl Bedrock {
    pub fn new(configuration: &SdkConfig) -> Self {
        Self {
            runtime: aws_sdk_bedrockruntime::Client::new(configuration).into(),
            choices: Vec::new(),
            listed: Vec::new(),
        }
    }

    pub async fn from_environment() -> Result<Self, SettingsError> {
        let settings = BedrockSettings::from_environment()?;
        let configuration = aws_configuration(settings.read_timeout()).await;
        Ok(Self::new(&configuration).with_listed_models(&configuration).await)
    }

    pub async fn with_listed_models(self, configuration: &SdkConfig) -> Self {
        Self { listed: list(configuration).await, ..self }
    }

    pub fn with_choices(mut self, choices: impl IntoIterator<Item = BedrockChoice>) -> Self {
        self.choices.extend(choices);
        self
    }
}

#[async_trait]
impl Provider for Bedrock {
    async fn models(&self) -> Result<Vec<ModelChoice>, SetupError> {
        Ok(match self.choices.is_empty() {
            true => self.listed.clone(),
            false => self.choices.iter().map(|choice| choice.model.clone()).collect(),
        })
    }

    fn takes_unlisted(&self) -> bool {
        self.choices.is_empty()
    }

    fn select(&self, wanted: ModelRequest<'_>) -> Result<ChatModel, ModelError> {
        let model = wanted.model;
        let choice = self.choices.iter().find(|choice| choice.model.model_id == model);
        let like = choice.and_then(|choice| choice.like.as_deref());
        let facts = like.and_then(|like| facts(model, like)).unwrap_or_default();

        let wire = Converse::new(model).with_facts(facts);
        let spec = wire.spec(model);
        let window = spec.and_then(|spec| spec.input_limit()).unwrap_or(UNKNOWN_CONTEXT_WINDOW);
        let output = spec.and_then(|spec| spec.output_limit());

        let mut fields = Map::new();
        let chosen = choice.and_then(|choice| choice.request_fields(wanted.thinking));
        for more in [drop_outdated_thinking(model), chosen].into_iter().flatten() {
            if let Value::Object(more) = more {
                fields.extend(more);
            }
        }

        let chat = ConverseChat {
            model: Model::new(wire, self.runtime.clone()),
            cache: if model.ends_with(UNCACHED) { CacheRetention::None } else { CacheRetention::Short },
            effort: wanted.thinking.filter(|_| choice.is_none()).and_then(effort),
            fields,
        };

        let mut chosen = ChatModel::new(model, chat).with_price_catalogue(PRICES).with_context_window(window);
        if let Some(tokens) = output {
            chosen = chosen.with_output_limit(tokens);
        }
        if let Some(like) = like {
            chosen = chosen.priced_like(like);
        }
        if let Some(price) = choice.and_then(|choice| choice.price) {
            chosen = chosen.with_price(price);
        }

        Ok(chosen)
    }

    fn open_session(&self, saved: &Value) -> Result<Session, serde_json::Error> {
        match saved {
            Value::Array(_) => python_sessions::session(saved),
            _ => Session::deserialize(saved),
        }
    }

    fn open_checkpoint(&self, saved: &Value) -> Result<Checkpoint, serde_json::Error> {
        match saved.get("messages") {
            Some(_) => python_sessions::checkpoint(saved),
            None => Checkpoint::deserialize(saved),
        }
    }
}

fn facts(model: &str, like: &str) -> Option<ModelFacts> {
    let mut spec = Converse::new(like).spec(like)?.clone();
    spec.id = model.to_owned();

    Some(ModelFacts::new(spec))
}
