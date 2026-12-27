use aws_config::SdkConfig;
use rig_bedrock::client::BedrockRuntime;
use rig_bedrock::completion::Converse;
use serde::Deserialize;
use serde_json::Value;
use tanuki_provider::rig_core::catalog::ModelFacts;
use tanuki_provider::rig_core::completion::CacheRetention;
use tanuki_provider::rig_core::driver::Model;
use tanuki_provider::{
    ChatModel, Checkpoint, ModelChoice, ModelError, ModelRequest, Provider, Session, SetupError, async_trait,
    effort,
};

use crate::choices::BedrockChoice;
use crate::listing::list;
use crate::python_sessions;
use crate::settings::{BedrockSettings, SettingsError, aws_configuration};
use crate::thinking::drop_outdated_thinking;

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
        let mut chosen =
            ChatModel::new(model, Model::new(wire, self.runtime.clone())).with_price_catalogue(PRICES);

        if let Some(like) = like {
            chosen = chosen.priced_like(like);
        }
        if let Some(price) = choice.and_then(|choice| choice.price) {
            chosen = chosen.with_price(price);
        }

        if model.ends_with(UNCACHED) {
            chosen = chosen.with_cache(CacheRetention::None);
        }
        if let Some(fields) = drop_outdated_thinking(model) {
            chosen = chosen.with_fields(fields);
        }
        match choice {
            None => chosen = chosen.with_effort(wanted.thinking.and_then(effort)),
            Some(choice) => {
                if let Some(fields) = choice.request_fields(wanted.thinking) {
                    chosen = chosen.with_fields(fields);
                }
            }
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
