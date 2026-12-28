use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tanuki_provider::{
    AssistantContent, Chat, ChatModel, ChatReply, ChatRequest, Message, ModelChoice, ModelError,
    ModelRequest, Provider, SetupError, Usage, async_trait,
};

use crate::fakes::MODEL;

#[derive(Clone, Default)]
pub struct FakeProvider {
    replies: Arc<Mutex<VecDeque<Result<ChatReply, ModelError>>>>,
    requests: Arc<Mutex<Vec<ChatRequest>>>,
    limits: Option<(u32, u32)>,
}

impl FakeProvider {
    pub fn with_limits(window: u32, output: u32) -> Self {
        Self { limits: Some((window, output)), ..Self::default() }
    }

    pub fn says(&self, text: &str) {
        self.replies([AssistantContent::text(text)]);
    }

    pub fn calls(&self, name: &str, call: &str, input: Value) {
        self.replies([AssistantContent::tool_call(call, name, input)]);
    }

    pub fn replies(&self, content: impl IntoIterator<Item = AssistantContent>) {
        self.answers(ChatReply { content: content.into_iter().collect(), ..ChatReply::default() });
    }

    pub fn answers(&self, reply: ChatReply) {
        let usage = Usage {
            input_tokens: Some(100),
            cache_read_tokens: Some(60),
            cache_write_tokens: Some(10),
            output_tokens: Some(20),
        };
        self.replies.lock().unwrap().push_back(Ok(ChatReply { usage, ..reply }));
    }

    pub fn fails(&self, error: ModelError) {
        self.replies.lock().unwrap().push_back(Err(error));
    }

    pub fn requests(&self) -> Vec<Value> {
        self.requests.lock().unwrap().iter().map(shown).collect()
    }

    pub fn definitions(&self) -> Value {
        json!(self.requests.lock().unwrap()[0].tools)
    }

    pub fn asked(&self) -> Vec<Value> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .map(|request| {
                let messages: Vec<Value> = request.messages.iter().map(|message| texts(message)).collect();
                json!({
                    "system": request.instructions,
                    "messages": messages,
                    "max_output_tokens": request.max_output_tokens,
                })
            })
            .collect()
    }
}

#[async_trait]
impl Chat for FakeProvider {
    async fn ask(&self, request: ChatRequest) -> Result<ChatReply, ModelError> {
        self.requests.lock().unwrap().push(request);
        let reply = self.replies.lock().unwrap().pop_front();
        reply.unwrap_or_else(|| Err(ModelError::Unavailable("nothing is left to say".to_owned())))
    }
}

#[async_trait]
impl Provider for FakeProvider {
    async fn models(&self) -> Result<Vec<ModelChoice>, SetupError> {
        Ok(vec![MODEL.into()])
    }

    fn select(&self, wanted: ModelRequest<'_>) -> Result<ChatModel, ModelError> {
        let model = ChatModel::new(wanted.model, self.clone());

        Ok(match self.limits {
            Some((window, output)) => model.with_context_window(window).with_output_limit(output),
            None => model,
        })
    }
}

fn shown(request: &ChatRequest) -> Value {
    let tools: Vec<_> = request.tools.iter().map(|tool| tool.name.as_str()).collect();
    json!({"system": request.instructions, "messages": request.messages, "tools": tools})
}

fn texts(message: &Message) -> Value {
    let message = json!(message);
    let content = message["content"].as_array().unwrap();
    let texts: Vec<_> = content.iter().filter_map(|part| part["text"].as_str()).collect();

    json!({"role": message["role"], "texts": texts})
}
