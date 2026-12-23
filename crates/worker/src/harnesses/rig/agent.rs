use std::sync::Arc;

use rig_agent::run::{AgentRunStep, PendingToolCall, ToolAnswer};
use rig_core::completion::CompletionRequest;
use rig_core::message::{AssistantContent, turn_delivered_no_answer};
use rig_core::tool::{ToolOutput, ToolResult};

use super::compaction::Compactor;
use super::error::AgentError;
use super::journal::Journal;
use super::ledger::Ledger;
use super::tools::Toolbox;
use super::turn::Turn;
use crate::models::ChatModel;

const INTERRUPTED: &str = "The worker was interrupted before this call finished, and the call was not \
                           repeated. It may have run partly or completely, including any tools it called \
                           itself. Check what already happened before you repeat any of it.";
const NUDGE: &str = "Your last message was empty. Answer now, or call a tool.";

pub struct Agent {
    pub model: ChatModel,
    pub instructions: String,
    pub toolbox: Toolbox,
    pub ledger: Arc<Ledger>,
    pub journal: Option<Journal>,
}

impl Agent {
    pub async fn run(&self, turn: &mut Turn) -> Result<String, AgentError> {
        let mut interrupted = matches!(turn.next_step()?, AgentRunStep::CallTools { .. });
        let mut nudged = false;

        loop {
            match turn.next_step()? {
                AgentRunStep::CallModel { .. } => {
                    let reply = self.ask(turn).await?;
                    if turn_delivered_no_answer(&reply) && !nudged {
                        nudged = true;
                        turn.ask_again(NUDGE)?;
                    }
                }
                AgentRunStep::CallTools { calls } => {
                    if !interrupted {
                        self.checkpoint(turn).await?;
                    }
                    for call in calls {
                        turn.answer(self.answer(call, interrupted).await?)?;
                    }
                    interrupted = false;
                }
                AgentRunStep::Done(response) => {
                    let output = response.output();
                    return if output.trim().is_empty() { Err(AgentError::Silent) } else { Ok(output) };
                }
            }
        }
    }

    async fn ask(&self, turn: &mut Turn) -> Result<Vec<AssistantContent>, AgentError> {
        if let Some(journal) = &self.journal {
            journal.steer(turn).await?;
        }
        let compactor = Compactor { model: &self.model, ledger: &self.ledger };
        compactor.compact(turn, &self.instructions, self.toolbox.schema()).await?;
        self.checkpoint(turn).await?;

        self.ledger.request().await?;
        let reply = self.model.ask(self.request(turn)?).await?;
        self.ledger.record(&reply).await?;
        turn.respond(&reply)?;

        if let Some(journal) = &self.journal {
            journal.tell(&reply.choice);
        }

        Ok(reply.choice)
    }

    fn request(&self, turn: &Turn) -> Result<CompletionRequest, AgentError> {
        let mut messages = turn.messages();
        let prompt = messages.pop().ok_or(AgentError::NoPrompt)?;

        Ok(CompletionRequest::new(Arc::unwrap_or_clone(prompt))
            .messages(messages)
            .preamble(&self.instructions)
            .tools(self.toolbox.definitions()))
    }

    async fn checkpoint(&self, turn: &Turn) -> Result<(), AgentError> {
        match &self.journal {
            Some(journal) => journal.checkpoint(turn, &self.ledger).await,
            None => Ok(()),
        }
    }

    async fn answer(&self, call: PendingToolCall, interrupted: bool) -> Result<ToolAnswer, AgentError> {
        let call = match call {
            PendingToolCall::Execute(call) => call,
            PendingToolCall::Malformed(call) => return Ok(call.answer(None)),
            _ => return Err(AgentError::UnknownCall),
        };

        if let Some(journal) = &self.journal {
            journal.start(call.tool_call());
        }

        let result = if interrupted && !self.toolbox.is_managed(call.name().as_str()) {
            ToolResult::success(ToolOutput::text(INTERRUPTED))
        } else {
            self.toolbox.call(call.tool_call()).await?
        };
        if result.is_success() {
            self.ledger.count_tool_call().await;
        }

        if let Some(journal) = &self.journal {
            journal.finish(call.tool_call(), result.is_success());
        }

        Ok(call.answer(result))
    }
}
