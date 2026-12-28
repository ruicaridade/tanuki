use std::sync::Arc;

use tanuki_provider::{
    AssistantContent, AssistantMessage, ChatModel, ChatReply, ChatRequest, ModelError, ToolCall, ToolContent,
    ToolResult,
};
use tracing::warn;

use super::compaction::Compactor;
use super::error::AgentError;
use super::journal::{Course, Journal};
use super::ledger::Ledger;
use super::tools::{Toolbox, answered};
use super::turn::Turn;

const INTERRUPTED: &str = "The worker was interrupted before this call finished, and the call was not \
                           repeated. It may have run partly or completely, including any tools it called \
                           itself. Check what already happened before you repeat any of it.";
const NUDGE: &str = "Your last message was empty. Answer now, or call a tool.";
const TOO_LONG: &str = "This conversation is too long for the model, even after summarizing it. Start a new \
                        conversation, or choose a model with a larger context window";
const LONGEST_QUOTE: usize = 200;

pub struct Agent {
    pub model: ChatModel,
    pub instructions: String,
    pub toolbox: Toolbox,
    pub ledger: Arc<Ledger>,
    pub journal: Option<Journal>,
}

impl Agent {
    pub async fn run(&self, turn: &mut Turn) -> Result<String, AgentError> {
        let quiet = self.journal.as_ref().is_some_and(Journal::sends_messages);
        let mut nudged = quiet;
        let mut unfinished = turn.unfinished_reply();

        loop {
            let interrupted = unfinished.is_some();
            let reply = match unfinished.take() {
                Some(reply) => reply,
                None => {
                    if self.steer(turn).await? == Course::Ended {
                        return Ok(String::new());
                    }
                    self.ask(turn).await?
                }
            };

            if !interrupted && !nudged && !reply.iter().any(AssistantContent::is_answer) {
                nudged = true;
                turn.ask_again(NUDGE);
                continue;
            }

            let calls: Vec<_> = reply.iter().filter_map(AssistantContent::as_tool_call).collect();
            if calls.is_empty() {
                let output: String = reply.iter().filter_map(AssistantContent::as_text).collect();
                let is_missing = output.trim().is_empty() && !quiet;
                return if is_missing { Err(AgentError::Silent) } else { Ok(output) };
            }

            if !interrupted {
                self.checkpoint(turn).await?;
            }
            let mut results = Vec::with_capacity(calls.len());
            for call in calls {
                results.push(self.answer(call, interrupted).await?);
            }
            turn.answer(results);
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
        let reply = match self.model.ask(self.request(turn)).await {
            Err(error) if error.is_overflow() => {
                warn!(%error, "the conversation is too long for the model, so it's compacted");
                self.ask_shortened(turn, &compactor).await?
            }
            reply => reply?,
        };
        self.ledger.record(&reply).await?;

        let ChatReply { content, vendor, .. } = reply;
        turn.respond(AssistantMessage { content: content.clone(), vendor });
        if let Some(journal) = &self.journal {
            journal.tell(&content);
        }

        Ok(content)
    }

    async fn ask_shortened(
        &self,
        turn: &mut Turn,
        compactor: &Compactor<'_>,
    ) -> Result<ChatReply, AgentError> {
        if !compactor.shorten(turn).await? {
            return Err(ModelError::Refused(TOO_LONG.to_owned()).into());
        }
        self.checkpoint(turn).await?;

        self.ledger.request().await?;
        match self.model.ask(self.request(turn)).await {
            Err(error) if error.is_overflow() => Err(ModelError::Refused(TOO_LONG.to_owned()).into()),
            reply => Ok(reply?),
        }
    }

    fn request(&self, turn: &Turn) -> ChatRequest {
        ChatRequest {
            instructions: self.instructions.clone(),
            messages: turn.messages().to_vec(),
            tools: self.toolbox.definitions(),
            max_output_tokens: None,
        }
    }

    async fn checkpoint(&self, turn: &Turn) -> Result<(), AgentError> {
        match &self.journal {
            Some(journal) => journal.checkpoint(turn, &self.ledger).await,
            None => Ok(()),
        }
    }

    async fn answer(&self, call: &ToolCall, interrupted: bool) -> Result<ToolResult, AgentError> {
        if let Some(text) = &call.invalid_arguments {
            return Ok(answered(call, vec![ToolContent::text(malformed(&call.name, text))], true));
        }

        if let Some(journal) = &self.journal {
            journal.start(call);
        }

        let result = if interrupted && !self.toolbox.is_managed(&call.name) {
            answered(call, vec![ToolContent::text(INTERRUPTED)], false)
        } else {
            self.toolbox.call(call).await?
        };
        if !result.is_error {
            self.ledger.count_tool_call().await;
        }

        if let Some(journal) = &self.journal {
            journal.finish(call, !result.is_error);
        }

        Ok(result)
    }
}

fn malformed(tool: &str, text: &str) -> String {
    let left_out = text.chars().count().saturating_sub(LONGEST_QUOTE);
    let mut quote: String = text.chars().take(LONGEST_QUOTE).collect();
    if left_out > 0 {
        quote.push_str(&format!("… ({left_out} more characters)"));
    }

    format!(
        "The arguments for tool `{tool}` are not a JSON object: {quote}. Call the tool again with a JSON \
         object as its arguments."
    )
}
