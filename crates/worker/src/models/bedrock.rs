use std::collections::HashMap;

use aws_config::SdkConfig;
use rig_bedrock::client::BedrockRuntime;
use rig_core::completion::CacheRetention;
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
        let mut chosen = ChatModel::new(model, self.runtime.completion(model));

        if model.ends_with(UNCACHED) {
            chosen = chosen.with_cache(CacheRetention::None);
        }
        if let Some(fields) = drop_outdated_thinking(model) {
            chosen = chosen.with_fields(fields);
        }
        if let Some(choice) = self.choices.get(model) {
            chosen = chosen.with_fields(choice.request_fields(thinking));
        }

        chosen
    }
}
