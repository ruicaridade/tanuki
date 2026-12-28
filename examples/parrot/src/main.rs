use std::convert::Infallible;
use std::process::ExitCode;

use serde_json::json;
use tanuki_provider::{
    AssistantContent, Chat, ChatModel, ChatReply, ChatRequest, Message, ModelChoice, ModelError,
    ModelRequest, Provider, SetupError, UserContent, Uuid, async_trait,
};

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

        Ok(ChatModel::new(MODEL, Polly))
    }
}

struct Polly;

#[async_trait]
impl Chat for Polly {
    async fn ask(&self, request: ChatRequest) -> Result<ChatReply, ModelError> {
        let heard = request.messages.iter().rev().find_map(|message| last_words(message.as_ref()));
        let heard = heard.unwrap_or("Hello?");

        let answer = match request.tools.iter().find(|tool| tool.name == SEND_MESSAGE) {
            Some(_) => AssistantContent::tool_call(
                Uuid::now_v7().to_string(),
                SEND_MESSAGE,
                json!({ "text": heard, "end_turn": true }),
            ),
            None => AssistantContent::text(heard),
        };

        Ok(ChatReply { content: vec![answer], ..ChatReply::default() })
    }
}

fn last_words(message: &Message) -> Option<&str> {
    let Message::User { content } = message else {
        return None;
    };

    content.iter().rev().find_map(|part| match part {
        UserContent::Text { text } => Some(text.as_str()),
        _ => None,
    })
}
