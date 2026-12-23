use std::mem;
use std::sync::Arc;

use rig_core::completion::CompletionRequest;
use serde_json::Value;

use super::compaction::Compactor;
use super::error::AgentError;
use super::history::History;
use super::journal::Journal;
use super::ledger::Ledger;
use super::messages::{Outcome, RequestPart, ToolCall, ToolReturn};
use super::tools::Toolbox;
use super::wire;
use crate::models::ChatModel;

const INTERRUPTED: &str = "The worker was interrupted before this call finished, and the call was not \
                           repeated. It may have run partly or completely, including any tools it called \
                           itself. Check what already happened before you repeat any of it.";
const NUDGE: &str = "Your last message was empty. Answer now, or call a tool.";
const LONGEST_SILENCE: usize = 1;

pub struct Agent {
    pub model: ChatModel,
    pub instructions: String,
    pub toolbox: Toolbox,
    pub ledger: Arc<Ledger>,
    pub journal: Option<Journal>,
}

impl Agent {
    pub async fn run(&self, history: &mut History) -> Result<String, AgentError> {
        let mut interrupted = history.unfinished_calls().is_some();
        let mut silences = 0;

        loop {
            let Some(calls) = history.unfinished_calls() else {
                self.ask(history).await?;
                continue;
            };

            if !calls.is_empty() {
                let answers = self.answer(calls, mem::take(&mut interrupted)).await?;
                history.request(answers);
                continue;
            }

            match history.answer().filter(|text| !text.trim().is_empty()) {
                Some(text) => return Ok(text),
                None if silences < LONGEST_SILENCE => {
                    silences += 1;
                    history.request(vec![RequestPart::user(NUDGE)]);
                }
                None => return Err(AgentError::Silent),
            }
        }
    }

    async fn ask(&self, history: &mut History) -> Result<(), AgentError> {
        if let Some(journal) = &self.journal {
            journal.steer(history).await?;
        }
        let compactor = Compactor {
            model: &self.model,
            ledger: &self.ledger,
        };
        compactor
            .compact(history, &self.instructions, self.toolbox.schema())
            .await?;
        self.checkpoint(history).await?;

        self.ledger.request().await?;
        let request = self.request(history)?;
        let reply = self.model.ask(request).await?;

        let response = wire::response(&reply, self.model.id(), Some(history.run()));
        self.ledger.record(&response).await?;
        let calls = response.calls().next().is_some();
        history.respond(response);

        if calls {
            self.checkpoint(history).await
        } else {
            Ok(())
        }
    }

    fn request(&self, history: &History) -> Result<CompletionRequest, AgentError> {
        let mut messages = wire::conversation(history.messages());
        let prompt = messages.pop().ok_or(AgentError::NoPrompt)?;

        Ok(CompletionRequest::new(prompt)
            .messages(messages)
            .preamble(&self.instructions)
            .tools(self.toolbox.definitions()))
    }

    async fn checkpoint(&self, history: &mut History) -> Result<(), AgentError> {
        match &self.journal {
            Some(journal) => journal.checkpoint(history, &self.ledger).await,
            None => Ok(()),
        }
    }

    async fn answer(&self, calls: Vec<ToolCall>, interrupted: bool) -> Result<Vec<RequestPart>, AgentError> {
        let mut answers = Vec::with_capacity(calls.len());

        for call in calls {
            let answer = if interrupted && !self.toolbox.is_managed(&call.tool_name) {
                ToolReturn::new(&call, Value::from(INTERRUPTED), Outcome::Success)
            } else {
                self.toolbox.call(&call).await?
            };
            if answer.outcome == Outcome::Success {
                self.ledger.count_tool_call().await;
            }
            answers.push(RequestPart::ToolReturn(answer));
        }

        Ok(answers)
    }
}
