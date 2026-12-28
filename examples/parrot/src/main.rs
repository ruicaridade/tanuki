use std::convert::Infallible;
use std::process::ExitCode;

use serde_json::{Value, json};
use tanuki_provider::rig_core::completion::{CompletionRequest, CompletionResponse, Usage};
use tanuki_provider::rig_core::message::{Api, AssistantContent, Message, Origin, UserContent};
use tanuki_provider::{
    Chat, ChatModel, ModelChoice, ModelError, ModelRequest, Provider, SetupError, Uuid, async_trait,
};

const NAME: &str = "parrot";
const MODEL: &str = "polly";
const SEND_MESSAGE: &str = "send_message";

tanuki_provider::provider!("parrot", Parrot::from_environment);

#[tokio::main]
async fn main() -> ExitCode {
    tanuki_worker::run().await
}

struct Parrot;

impl Parrot {
    async fn from_environment() -> Result<Self, Infallible> {
        Ok(Self)
    }
}

#[async_trait]
impl Provider for Parrot {
    async fn models(&self) -> Result<Vec<ModelChoice>, SetupError> {
        Ok(vec![MODEL.to_owned().into()])
    }

    fn select(&self, wanted: ModelRequest<'_>) -> Result<ChatModel, ModelError> {
        if wanted.model != MODEL {
            return Err(ModelError::Unknown(wanted.model.to_owned()));
        }

        Ok(ChatModel::from_chat(MODEL, Polly))
    }
}

struct Polly;

#[async_trait]
impl Chat for Polly {
    fn name(&self) -> &str {
        NAME
    }

    async fn ask(&self, request: CompletionRequest) -> Result<CompletionResponse, ModelError> {
        let heard = request.chat_history.iter().rev().find_map(|message| last_words(message.as_ref()));
        let heard = heard.unwrap_or("Hello?");

        let answer = match request.tools.iter().find(|tool| tool.name == SEND_MESSAGE) {
            Some(tool) => AssistantContent::tool_call(
                Uuid::now_v7().to_string(),
                tool.name.clone(),
                json!({ "text": heard, "end_turn": true }),
            ),
            None => AssistantContent::text(heard),
        };

        let origin = Origin::new(Api::from_static(NAME), NAME, MODEL);
        Ok(CompletionResponse::new(vec![answer], Usage::default(), origin, Value::Null))
    }
}

fn last_words(message: &Message) -> Option<&str> {
    let Message::User { content } = message else {
        return None;
    };

    content.iter().rev().find_map(|part| match part {
        UserContent::Text(text) => Some(text.text.as_str()),
        _ => None,
    })
}
