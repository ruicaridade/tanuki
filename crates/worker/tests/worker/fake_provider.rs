use std::sync::{Arc, Mutex, OnceLock};

use axum::http::StatusCode;
use serde_json::{Value, json};
use tanuki_provider::rig_core::completion::{CompletionRequest, Usage};
use tanuki_provider::rig_core::message::{AssistantContent, Message};
use tanuki_provider::rig_core::test_utils::{MockCompletionModel, MockTurn};
use tanuki_provider::{ChatModel, ModelChoice, ModelError, ModelRequest, Provider, SetupError, async_trait};

use crate::fakes::MODEL;

#[derive(Clone, Default)]
pub struct FakeProvider {
    turns: Arc<Mutex<Vec<MockTurn>>>,
    model: Arc<OnceLock<MockCompletionModel>>,
}

impl FakeProvider {
    pub fn says(&self, text: &str) {
        self.replies([AssistantContent::text(text)]);
    }

    pub fn calls(&self, name: &str, call: &str, input: Value) {
        self.answers(MockTurn::tool_call(call, name, input));
    }

    pub fn replies(&self, content: impl IntoIterator<Item = AssistantContent>) {
        self.answers(MockTurn::from_contents(content));
    }

    pub fn refuses(&self, status: StatusCode, message: &str) {
        self.turns.lock().unwrap().push(MockTurn::provider_response_error(status, message, "request-1"));
    }

    pub fn requests(&self) -> Vec<Value> {
        self.model().requests().iter().map(shown).collect()
    }

    fn answers(&self, turn: MockTurn) {
        let mut usage = Usage::default();
        usage.input_tokens = Some(100);
        usage.output_tokens = Some(20);
        usage.cached_input_tokens = Some(60);
        usage.cache_creation_input_tokens = Some(10);
        self.turns.lock().unwrap().push(turn.with_usage(usage));
    }

    fn model(&self) -> &MockCompletionModel {
        self.model.get_or_init(|| MockCompletionModel::from_turns(self.turns.lock().unwrap().drain(..)))
    }
}

#[async_trait]
impl Provider for FakeProvider {
    async fn models(&self) -> Result<Vec<ModelChoice>, SetupError> {
        Ok(vec![MODEL.into()])
    }

    fn select(&self, wanted: ModelRequest<'_>) -> Result<ChatModel, ModelError> {
        Ok(ChatModel::new(wanted.model, self.model().clone()))
    }
}

fn shown(request: &CompletionRequest) -> Value {
    let mut system = Vec::new();
    let mut messages = Vec::new();

    for message in &request.chat_history {
        match &**message {
            Message::System { content } => system.push(content.as_str()),
            message => messages.push(json!(message)),
        }
    }

    let tools: Vec<_> = request.tools.iter().map(|tool| tool.name.as_str()).collect();
    json!({"system": system.join("\n"), "messages": messages, "tools": tools})
}
