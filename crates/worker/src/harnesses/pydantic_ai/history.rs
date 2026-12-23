use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tanuki_protocol::{HarnessMessage, TurnUsage};
use uuid::Uuid;

use super::messages::{ModelMessage, ModelRequest, ModelResponse, RequestPart, Tokens, ToolCall, transcript};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub messages: Vec<ModelMessage>,
    #[serde(default)]
    pub usage: Tokens,
    #[serde(default)]
    pub runs: BTreeSet<String>,
}

pub struct History {
    snapshot: Snapshot,
    run: String,
}

impl History {
    pub fn new(mut snapshot: Snapshot) -> Self {
        let run = Uuid::now_v7().to_string();
        snapshot.runs.insert(run.clone());

        Self { snapshot, run }
    }

    pub fn asking(text: &str) -> Self {
        let mut history = Self::new(Snapshot::default());
        history.request(vec![RequestPart::user(text)]);
        history
    }

    pub fn run(&self) -> &str {
        &self.run
    }

    pub fn messages(&self) -> &[ModelMessage] {
        &self.snapshot.messages
    }

    pub fn unfinished_calls(&self) -> Option<Vec<ToolCall>> {
        match self.snapshot.messages.last()? {
            ModelMessage::Response(response) => Some(response.calls().cloned().collect()),
            ModelMessage::Request(_) => None,
        }
    }

    pub fn answer(&self) -> Option<String> {
        match self.snapshot.messages.last()? {
            ModelMessage::Response(response) => Some(response.text()),
            ModelMessage::Request(_) => None,
        }
    }

    pub fn request(&mut self, parts: Vec<RequestPart>) {
        let request = ModelRequest::new(parts, Some(&self.run));
        self.snapshot.messages.push(ModelMessage::Request(request));
    }

    pub fn respond(&mut self, response: ModelResponse) {
        self.snapshot
            .messages
            .push(ModelMessage::Response(Box::new(response)));
    }

    pub fn steer(&mut self, texts: Vec<String>) {
        let parts = texts.into_iter().map(RequestPart::user);

        match self.snapshot.messages.last_mut() {
            Some(ModelMessage::Request(request)) => request.parts.extend(parts),
            _ => self.request(parts.collect()),
        }
    }

    pub fn summarize(&mut self, replaced: usize, summary: String) {
        let request = ModelRequest::new(vec![RequestPart::summary(summary)], None);
        self.snapshot
            .messages
            .splice(..replaced, [ModelMessage::Request(request)]);
    }

    pub fn checkpoint(&mut self, spent: TurnUsage) -> Result<Value, serde_json::Error> {
        self.snapshot.usage = spent.into();
        serde_json::to_value(&self.snapshot)
    }

    pub fn state(&self) -> Result<Value, serde_json::Error> {
        serde_json::to_value(&self.snapshot.messages)
    }

    pub fn transcript(&self) -> Result<Vec<HarnessMessage>, serde_json::Error> {
        let of_this_turn =
            |message: &&ModelMessage| message.run().is_some_and(|run| self.snapshot.runs.contains(run));

        transcript(self.snapshot.messages.iter().filter(of_this_turn))
    }
}
