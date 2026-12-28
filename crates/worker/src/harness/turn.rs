use std::sync::Arc;

use tanuki_protocol::TurnUsage;
use tanuki_provider::{
    AssistantContent, AssistantMessage, Checkpoint, Message, Session, ToolResult, UserContent,
};

use super::error::AgentError;

const TURN_ENDED: &str = "[I ended my turn here.]";

pub struct Turn {
    messages: Vec<Arc<Message>>,
    summarized: bool,
    earlier: usize,
}

impl Turn {
    pub fn start(session: Session, text: &str) -> Self {
        let Session { mut messages, summarized } = session;
        let earlier = messages.len();
        messages.push(Arc::new(Message::user(text)));

        Self { messages, summarized, earlier }
    }

    pub fn resume(checkpoint: Checkpoint) -> Result<Self, AgentError> {
        let Checkpoint { session: Session { messages, summarized }, earlier, .. } = checkpoint;
        if messages.is_empty() {
            return Err(AgentError::NoPrompt);
        }

        Ok(Self { messages, summarized, earlier })
    }

    pub fn unfinished_reply(&self) -> Option<Vec<AssistantContent>> {
        match self.messages.last()?.as_ref() {
            Message::Assistant(reply) => Some(reply.content.clone()),
            Message::User { .. } => None,
        }
    }

    pub fn respond(&mut self, reply: AssistantMessage) {
        if !reply.content.iter().all(AssistantContent::is_blank) {
            self.messages.push(Arc::new(Message::Assistant(reply)));
        }
    }

    pub fn answer(&mut self, results: Vec<ToolResult>) {
        let content = results.into_iter().map(UserContent::ToolResult).collect();
        self.messages.push(Arc::new(Message::User { content }));
    }

    pub fn ask_again(&mut self, feedback: &str) {
        self.messages.push(Arc::new(Message::user(feedback)));
    }

    pub fn steer(&mut self, texts: Vec<String>) {
        let content = texts.into_iter().map(UserContent::text);

        match self.messages.last_mut().map(Arc::make_mut) {
            Some(Message::User { content: last }) => last.extend(content),
            _ => self.messages.push(Arc::new(Message::User { content: content.collect() })),
        }
    }

    pub fn summarize(&mut self, replaced: usize, summary: String) {
        self.messages.splice(..replaced, [Arc::new(Message::user(summary))]);
        self.summarized = true;
        self.earlier = self.earlier.saturating_sub(replaced) + 1;
    }

    pub fn messages(&self) -> &[Arc<Message>] {
        &self.messages
    }

    pub fn own_messages(&self) -> &[Arc<Message>] {
        self.messages.get(self.earlier..).unwrap_or_default()
    }

    pub fn is_summarized(&self) -> bool {
        self.summarized
    }

    pub fn checkpoint(&self, usage: TurnUsage) -> Checkpoint {
        Checkpoint { session: self.session(), earlier: self.earlier, usage }
    }

    pub fn close(&self) -> Session {
        let mut session = self.session();
        let is_silent = |reply: &AssistantContent| match reply {
            AssistantContent::Text { text, .. } => text.trim().is_empty(),
            AssistantContent::Reasoning { .. } => true,
            AssistantContent::ToolCall(_) | AssistantContent::Opaque { .. } => false,
        };

        if let Some(Message::Assistant(reply)) = session.messages.last().map(Arc::as_ref) {
            if !reply.content.iter().all(is_silent) {
                return session;
            }
            session.messages.pop();
        }

        session.messages.push(Arc::new(Message::assistant(TURN_ENDED)));
        session
    }

    fn session(&self) -> Session {
        Session { messages: self.messages.clone(), summarized: self.summarized }
    }
}
