mod cut;
mod prompts;
mod tokens;

use tanuki_provider::{
    AssistantContent, ChatModel, ChatReply, ChatRequest, Message, ModelError, Stop, Summary,
};
use thiserror::Error;
use tracing::warn;

use super::error::AgentError;
use super::ledger::Ledger;
use super::turn::Turn;
use cut::Compaction;

const FULL_PERCENT: u64 = 70;
const KEPT_TOKENS: u64 = 20_000;
const HISTORY: &str = "the summary";
const LATEST_TURN: &str = "the summary of the latest turn";

#[derive(Debug, Error)]
enum CompactionError {
    #[error(transparent)]
    Agent(#[from] AgentError),
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error("{0} is incomplete, because it reached the output limit")]
    Truncated(&'static str),
    #[error("{0} called a tool instead")]
    CalledTool(&'static str),
    #[error("{0} is empty")]
    Empty(&'static str),
}

pub struct Compactor<'a> {
    pub model: &'a ChatModel,
    pub ledger: &'a Ledger,
    pub instructions: &'a str,
    pub tools: &'a str,
}

impl Compactor<'_> {
    pub async fn compact(&self, turn: &mut Turn) -> Result<(), AgentError> {
        let window = u64::from(self.model.context_window());
        if self.tokens(turn) <= window * FULL_PERCENT / 100 {
            return Ok(());
        }

        let Some(work) = Compaction::prepare(turn.messages(), turn.is_summarized(), kept(window), false)
        else {
            return Ok(());
        };

        match self.summarize(&work, window).await {
            Ok(summary) => turn.summarize(work.replaced, summary),
            Err(CompactionError::Agent(error)) => return Err(error),
            Err(error) => warn!(%error, "the conversation couldn't be compacted"),
        }
        Ok(())
    }

    pub async fn shorten(&self, turn: &mut Turn) -> Result<bool, AgentError> {
        let window = u64::from(self.model.context_window()).min(self.tokens(turn) * FULL_PERCENT / 100);
        let Some(work) = Compaction::prepare(turn.messages(), turn.is_summarized(), kept(window), true)
        else {
            return Ok(false);
        };

        match self.summarize(&work, window).await {
            Ok(summary) => {
                turn.summarize(work.replaced, summary);
                Ok(true)
            }
            Err(CompactionError::Agent(error)) => Err(error),
            Err(CompactionError::Model(error)) if !error.is_permanent() => Err(error.into()),
            Err(error) => {
                warn!(%error, "the conversation couldn't be compacted");
                Ok(false)
            }
        }
    }

    fn tokens(&self, turn: &Turn) -> u64 {
        tokens::in_request(self.instructions, self.tools, turn.messages())
    }

    async fn summarize(&self, work: &Compaction, window: u64) -> Result<String, CompactionError> {
        let previous = work.previous.as_ref();

        let mut text = if work.history.is_empty() {
            previous.map_or(prompts::NO_HISTORY, |summary| &summary.text).to_owned()
        } else {
            let known = previous.and_then(Summary::with_files);
            self.ask(prompts::history(&work.history, known.as_deref()), window, HISTORY).await?
        };
        if !work.latest_turn.is_empty() {
            let latest = self.ask(prompts::latest_turn(&work.latest_turn), window, LATEST_TURN).await?;
            text = prompts::merged(text, &latest);
        }

        let summary = Summary {
            text,
            read_files: work.read_files.clone(),
            modified_files: work.modified_files.clone(),
        };
        Ok(summary.message().unwrap_or_default())
    }

    async fn ask(&self, prompt: String, window: u64, label: &'static str) -> Result<String, CompactionError> {
        let prompt = Message::user(prompt);
        let input = tokens::in_request(prompts::SYSTEM, "", &[&prompt]);
        let limit = self.model.output_limit().map(u64::from);
        let request = ChatRequest {
            instructions: prompts::SYSTEM.to_owned(),
            messages: vec![prompt.into()],
            tools: Vec::new(),
            max_output_tokens: limit.map(|limit| tokens::output_room(window, input).min(limit)),
        };

        self.ledger.request().await?;
        let reply = self.model.ask(request).await?;
        self.ledger.record(&reply).await?;

        read(&reply, label)
    }
}

fn read(reply: &ChatReply, label: &'static str) -> Result<String, CompactionError> {
    if reply.stop == Stop::OutOfTokens {
        return Err(CompactionError::Truncated(label));
    }
    if reply.content.iter().any(|content| content.as_tool_call().is_some()) {
        return Err(CompactionError::CalledTool(label));
    }

    let texts: Vec<_> = reply.content.iter().filter_map(AssistantContent::as_text).collect();
    let text = texts.join("\n");
    if text.trim().is_empty() { Err(CompactionError::Empty(label)) } else { Ok(text) }
}

fn kept(window: u64) -> u64 {
    KEPT_TOKENS.min(window / 4)
}
