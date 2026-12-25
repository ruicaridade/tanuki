use std::sync::Arc;

use rig_agent::run::{AgentRunStep, PendingToolCall, ToolAnswer};
use rig_core::completion::{CompletionRequest, CompletionResponse};
use rig_core::message::{AssistantContent, turn_delivered_no_answer};
use rig_core::tool::{ToolOutput, ToolResult};
use tanuki_provider::{ChatModel, ModelError};
use tracing::warn;

use super::compaction::Compactor;
use super::error::AgentError;
use super::journal::{Course, Journal};
use super::ledger::Ledger;
use super::tools::Toolbox;
use super::turn::Turn;

const INTERRUPTED: &str = "The worker was interrupted before this call finished, and the call was not \
                           repeated. It may have run partly or completely, including any tools it called \
                           itself. Check what already happened before you repeat any of it.";
const NUDGE: &str = "Your last message was empty. Answer now, or call a tool.";
const TOO_LONG: &str = "This conversation is too long for the model, even after summarizing it. Start a new \
                        conversation, or choose a model with a larger context window";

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
        let quiet = self.journal.as_ref().is_some_and(Journal::sends_messages);
        let mut nudged = quiet;

        loop {
            match turn.next_step()? {
                AgentRunStep::CallModel { .. } => {
                    if self.steer(turn).await? == Course::Ended {
                        return Ok(String::new());
                    }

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
                    let is_missing = output.trim().is_empty() && !quiet;
                    return if is_missing { Err(AgentError::Silent) } else { Ok(output) };
                }
            }
        }
    }

    async fn steer(&self, turn: &mut Turn) -> Result<Course, AgentError> {
        match &self.journal {
            Some(journal) => journal.steer(turn).await,
            None => Ok(Course::Ahead),
        }
    }

    async fn ask(&self, turn: &mut Turn) -> Result<Vec<AssistantContent>, AgentError> {
        let compactor = Compactor {
            model: &self.model,
            ledger: &self.ledger,
            instructions: &self.instructions,
            tools: self.toolbox.schema(),
        };
        compactor.compact(turn).await?;
        self.checkpoint(turn).await?;

        self.ledger.request().await?;
        let reply = match self.model.ask(self.request(turn)?).await {
            Err(error) if error.is_overflow() => {
                warn!(%error, "the conversation is too long for the model, so it's compacted");
                self.ask_shortened(turn, &compactor).await?
            }
            reply => reply?,
        };
        self.ledger.record(&reply).await?;
        turn.respond(&reply)?;

        if let Some(journal) = &self.journal {
            journal.tell(&reply.choice);
        }

        Ok(reply.choice)
    }

    async fn ask_shortened(
        &self,
        turn: &mut Turn,
        compactor: &Compactor<'_>,
    ) -> Result<CompletionResponse, AgentError> {
        if !compactor.shorten(turn).await? {
            return Err(ModelError::Refused(TOO_LONG.to_owned()).into());
        }
        self.checkpoint(turn).await?;

        self.ledger.request().await?;
        match self.model.ask(self.request(turn)?).await {
            Err(error) if error.is_overflow() => Err(ModelError::Refused(TOO_LONG.to_owned()).into()),
            reply => Ok(reply?),
        }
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
