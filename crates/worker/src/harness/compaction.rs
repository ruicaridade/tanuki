use std::mem;

use rig_core::catalog::ModelSpec;
use rig_core::completion::{CompletionRequest, UnsupportedOption};
use rig_core::conversation::{Conversation, Entry};
use rig_memory::{
    CompactionPreparation, SummaryFailure, SummaryState, merge_split_turn, no_history, prepare_compaction,
    request_tokens, summary_author, summary_request, summary_text, turn_prefix_request,
};
use tanuki_provider::{ChatModel, ModelError, UNKNOWN_CONTEXT_WINDOW};
use thiserror::Error;
use tracing::warn;

use super::error::AgentError;
use super::ledger::Ledger;
use super::turn::Turn;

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
    pub instructions: &'a str,
    pub tools: &'a str,
}

impl Compactor<'_> {
    pub async fn compact(&self, turn: &mut Turn) -> Result<(), AgentError> {
        let Some(spec) = self.model.spec() else {
            return Ok(());
        };
        let window = window(&spec);
        let conversation = conversation(turn);
        if self.tokens(&conversation) <= window * FULL_PERCENT / 100 {
            return Ok(());
        }

        let Some(work) = prepare_compaction(&conversation, kept(window), false) else {
            return Ok(());
        };

        match self.summarize(&work, &spec).await {
            Ok(summary) => turn.summarize(work.replaces.len(), summary),
            Err(CompactionError::Agent(error)) => Err(error),
            Err(error) => {
                warn!(%error, "the conversation couldn't be compacted");
                Ok(())
            }
        }
    }

    pub async fn shorten(&self, turn: &mut Turn) -> Result<bool, AgentError> {
        let Some(mut spec) = self.model.spec() else {
            return Ok(false);
        };
        let conversation = conversation(turn);
        let window = window(&spec).min(self.tokens(&conversation) * FULL_PERCENT / 100);
        spec.context_window = u32::try_from(window).ok();

        let Some(work) = prepare_compaction(&conversation, kept(window), true) else {
            return Ok(false);
        };

        match self.summarize(&work, &spec).await {
            Ok(summary) => {
                turn.summarize(work.replaces.len(), summary)?;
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

    fn tokens(&self, conversation: &Conversation) -> u64 {
        request_tokens((Some(self.instructions), Some(self.tools)), conversation.messages(), None)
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
        self.ledger.record(&reply).await?;

        Ok(summary_text(&reply, label)?)
    }
}

fn window(spec: &ModelSpec) -> u64 {
    u64::from(spec.input_limit().unwrap_or(UNKNOWN_CONTEXT_WINDOW))
}

fn kept(window: u64) -> u64 {
    KEPT_TOKENS.min(window / 4)
}

fn conversation(turn: &Turn) -> Conversation {
    let mut conversation = Conversation::new();
    let mut summarized = turn.is_summarized();

    for message in turn.messages() {
        let entry = Entry::new(message);
        conversation.push(if mem::take(&mut summarized) { entry.by(summary_author()) } else { entry });
    }

    conversation
}
