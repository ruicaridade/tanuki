use std::mem;
use std::sync::Arc;

use rig_agent::run::{AgentRun, AgentRunStep, ModelTurn, PromptError, RetryRequest, ToolAnswer, TurnPolicy};
use rig_core::completion::{CompletionResponse, Usage};
use rig_core::message::{AssistantContent, Message, UserContent};
use serde_json::Value;
use tanuki_protocol::TurnUsage;
use tanuki_provider::{Checkpoint, Session};

use super::error::AgentError;

const TURN_ENDED: &str = "[I ended my turn here.]";

pub struct Turn {
    run: AgentRun,
    summarized: bool,
    earlier: usize,
}

impl Turn {
    pub fn start(session: Session, text: &str) -> Result<Self, AgentError> {
        let Session { mut messages, summarized } = session;
        let earlier = messages.len();
        messages.push(Arc::new(Message::user(text)));

        Ok(Self { run: run(messages)?, summarized, earlier })
    }

    pub fn resume(checkpoint: Checkpoint) -> Result<Self, AgentError> {
        let Checkpoint { session, earlier, .. } = checkpoint;

        Ok(Self { run: run(session.messages)?, summarized: session.summarized, earlier })
    }

    pub fn next_step(&mut self) -> Result<AgentRunStep, AgentError> {
        Ok(self.run.next_step()?)
    }

    pub fn respond(&mut self, reply: &CompletionResponse) -> Result<(), AgentError> {
        let policy = policy(&reply.choice)?;
        let reply = ModelTurn { raw: Value::Null, ..ModelTurn::from_policy(reply, policy) };

        respond(&mut self.run, reply)
    }

    pub fn answer(&mut self, answer: ToolAnswer) -> Result<(), AgentError> {
        Ok(self.run.answer(answer)?)
    }

    pub fn ask_again(&mut self, feedback: &str) -> Result<(), AgentError> {
        Ok(self.run.retry_model_turn(RetryRequest::Feedback(feedback.to_owned()))?)
    }

    pub fn steer(&mut self, texts: Vec<String>) -> Result<(), AgentError> {
        let mut messages = self.messages();
        let content = texts.into_iter().map(UserContent::text);

        match messages.last_mut().map(Arc::make_mut) {
            Some(Message::User { content: last }) => last.extend(content),
            _ => messages.push(Arc::new(Message::User { content: content.collect() })),
        }

        self.run = run(messages)?;
        Ok(())
    }

    pub fn summarize(&mut self, replaced: usize, summary: String) -> Result<(), AgentError> {
        let mut messages = self.messages();
        messages.splice(..replaced, [Arc::new(Message::user(summary))]);

        self.run = run(messages)?;
        self.summarized = true;
        self.earlier = self.earlier.saturating_sub(replaced) + 1;
        Ok(())
    }

    pub fn messages(&self) -> Vec<Arc<Message>> {
        self.run.input_chat_history().iter().chain(self.run.messages()).cloned().collect()
    }

    pub fn session(&self) -> Session {
        Session { messages: self.messages(), summarized: self.summarized }
    }

    pub fn close(&self) -> Session {
        let mut messages = self.messages();
        let is_empty = |reply: &AssistantContent| match reply {
            AssistantContent::Text(said) => said.text.trim().is_empty(),
            AssistantContent::Reasoning(_) => true,
            _ => false,
        };

        if let Some(Message::Assistant(reply)) = messages.last().map(Arc::as_ref) {
            if !reply.content.iter().all(is_empty) {
                return self.session();
            }
            messages.pop();
        }

        messages.push(Arc::new(Message::assistant(TURN_ENDED)));
        Session { messages, summarized: self.summarized }
    }

    pub fn checkpoint(&self, usage: TurnUsage) -> Checkpoint {
        Checkpoint { session: self.session(), earlier: self.earlier, usage }
    }

    pub fn own_messages(&self) -> Vec<Arc<Message>> {
        self.messages().into_iter().skip(self.earlier).collect()
    }

    pub fn is_summarized(&self) -> bool {
        self.summarized
    }
}

fn run(mut messages: Vec<Arc<Message>>) -> Result<AgentRun, AgentError> {
    let reply = match messages.last().map(Arc::as_ref) {
        Some(Message::Assistant(reply)) => Some(reply.clone()),
        _ => None,
    };
    if reply.is_some() {
        messages.pop();
    }

    let prompt = messages.pop().ok_or(AgentError::NoPrompt)?;
    let mut run = AgentRun::new(Arc::unwrap_or_clone(prompt)).with_history(messages).max_turns(usize::MAX);

    if let Some(mut reply) = reply {
        let content = mem::take(&mut reply.content);
        let policy = policy(&content)?;
        respond(&mut run, ModelTurn::new(reply, content, Usage::default(), policy, Value::Null))?;
    }

    Ok(run)
}

fn respond(run: &mut AgentRun, reply: ModelTurn) -> Result<(), AgentError> {
    run.next_step()?;
    run.model_response(reply)?;
    Ok(())
}

fn policy(content: &[AssistantContent]) -> Result<TurnPolicy, AgentError> {
    let called = content
        .iter()
        .filter_map(AssistantContent::as_tool_call)
        .map(|call| call.function.name.as_str().to_owned())
        .collect();

    Ok(TurnPolicy::new(called, None, None).map_err(PromptError::from)?)
}
