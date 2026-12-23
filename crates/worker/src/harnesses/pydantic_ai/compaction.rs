use rig_core::catalog::ModelSpec;
use rig_core::completion::{CompletionRequest, UnsupportedOption};
use rig_core::conversation::{Conversation, Entry};
use rig_core::message::Message;
use rig_memory::{
    CompactionPreparation, SummaryFailure, SummaryState, merge_split_turn, no_history, prepare_compaction,
    request_tokens, summary_author, summary_request, summary_text, turn_prefix_request,
};
use thiserror::Error;
use tracing::warn;

use super::error::AgentError;
use super::history::History;
use super::ledger::Ledger;
use super::messages::{ModelMessage, RequestPart};
use super::wire;
use crate::models::{ChatModel, ModelError, UNKNOWN_CONTEXT_WINDOW};

const FULL_PERCENT: u64 = 70;
const KEPT_TOKENS: u64 = 20_000;

#[derive(Debug, Error)]
enum CompactionError {
    #[error(transparent)]
    Agent(#[from] AgentError),
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error(transparent)]
    Option(#[from] UnsupportedOption),
    #[error(transparent)]
    Summary(#[from] SummaryFailure),
}

pub struct Compactor<'a> {
    pub model: &'a ChatModel,
    pub ledger: &'a Ledger,
}

impl Compactor<'_> {
    pub async fn compact(
        &self,
        history: &mut History,
        instructions: &str,
        tools: &str,
    ) -> Result<(), AgentError> {
        let Some(spec) = self.model.spec() else {
            return Ok(());
        };
        let window = u64::from(spec.input_limit().unwrap_or(UNKNOWN_CONTEXT_WINDOW));
        let conversation = conversation(history.messages());
        let tokens = request_tokens((Some(instructions), Some(tools)), conversation.messages(), None);
        if tokens <= window * FULL_PERCENT / 100 {
            return Ok(());
        }

        let kept = KEPT_TOKENS.min(window / 4);
        let Some(work) = prepare_compaction(&conversation, kept, false) else {
            return Ok(());
        };

        match self.summarize(&work, &spec).await {
            Ok(summary) => {
                history.summarize(work.replaces.len(), summary);
                Ok(())
            }
            Err(CompactionError::Agent(error)) => Err(error),
            Err(error) => {
                warn!(%error, "the conversation couldn't be compacted");
                Ok(())
            }
        }
    }

    async fn summarize(
        &self,
        work: &CompactionPreparation,
        spec: &ModelSpec,
    ) -> Result<String, CompactionError> {
        let previous = work.previous.as_ref();

        let mut summary = if work.to_summarize.is_empty() {
            no_history(previous)
        } else {
            let request = summary_request(&work.to_summarize, (previous, ""), spec, None)?;
            self.ask(request, "the summary").await?
        };
        if !work.turn_prefix.is_empty() {
            let request = turn_prefix_request(&work.turn_prefix, "", spec, None)?;
            let prefix = self.ask(request, "the summary of the latest turn").await?;
            summary = merge_split_turn(&summary, &prefix);
        }

        let state = SummaryState {
            summary,
            read_files: work.files.read_files.clone(),
            modified_files: work.files.modified_files.clone(),
        };
        Ok(state.message().unwrap_or_default())
    }

    async fn ask(&self, request: CompletionRequest, label: &'static str) -> Result<String, CompactionError> {
        self.ledger.request().await?;
        let reply = self.model.ask(request).await?;
        self.ledger
            .record(&wire::response(&reply, self.model.id(), None))
            .await?;

        Ok(summary_text(&reply, label)?)
    }
}

fn conversation(messages: &[ModelMessage]) -> Conversation {
    let mut conversation = Conversation::new();
    for message in messages {
        conversation.push(match summary(message) {
            Some(text) => Entry::new(Message::user(text)).by(summary_author()),
            None => Entry::new(wire::message(message)),
        });
    }

    conversation
}

fn summary(message: &ModelMessage) -> Option<&str> {
    match message {
        ModelMessage::Request(request) => match request.parts.as_slice() {
            [RequestPart::Compaction(summary)] => summary.content.as_deref(),
            _ => None,
        },
        ModelMessage::Response(_) => None,
    }
}
