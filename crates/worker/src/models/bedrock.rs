use std::collections::HashMap;

use aws_config::SdkConfig;
use rig_bedrock::client::BedrockRuntime;
use rig_bedrock::completion::Converse;
use rig_core::catalog::ModelFacts;
use rig_core::completion::CacheRetention;
use rig_core::driver::Model;
use tanuki_protocol::BotThinking;

use super::thinking::drop_outdated_thinking;
use super::{BedrockChoice, ChatModel, Models};

const UNCACHED: &str = "amazon.nova-micro-v1:0";

pub struct BedrockModels {
    runtime: BedrockRuntime,
    choices: HashMap<String, BedrockChoice>,
}

impl BedrockModels {
    pub fn new(configuration: &SdkConfig) -> Self {
        Self { runtime: aws_sdk_bedrockruntime::Client::new(configuration).into(), choices: HashMap::new() }
    }

    pub fn with_choices(mut self, choices: impl IntoIterator<Item = BedrockChoice>) -> Self {
        let choices = choices.into_iter().map(|choice| (choice.model_id.clone(), choice));
        self.choices.extend(choices);
        self
    }
}

impl Models for BedrockModels {
    fn select(&self, model: &str, thinking: BotThinking) -> ChatModel {
        let choice = self.choices.get(model);
        let like = choice.and_then(|choice| choice.like.as_deref());
        let facts = like.and_then(|like| facts(model, like)).unwrap_or_default();

        let wire = Converse::new(model).with_facts(facts);
        let mut chosen = ChatModel::new(model, Model::new(wire, self.runtime.clone()));

        if let Some(like) = like {
            chosen = chosen.priced_like(like);
        }

        if model.ends_with(UNCACHED) {
            chosen = chosen.with_cache(CacheRetention::None);
        }
        if let Some(fields) = drop_outdated_thinking(model) {
            chosen = chosen.with_fields(fields);
        }
        if let Some(choice) = choice {
            chosen = chosen.with_fields(choice.request_fields(thinking));
        }

        chosen
    }
}

fn facts(model: &str, like: &str) -> Option<ModelFacts> {
    let mut spec = Converse::new(like).spec(like)?.clone();
    spec.id = model.to_owned();

    Some(ModelFacts::new(spec))
}
