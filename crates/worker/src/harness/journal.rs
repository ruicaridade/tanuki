use serde_json::Value;
use tanuki_protocol::Progress;
use tanuki_provider::{AssistantContent, ToolCall};

use super::error::AgentError;
use super::ledger::Ledger;
use super::turn::Turn;
use crate::activity::detail;
use crate::channel::Channel;

pub struct Journal {
    channel: Channel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Course {
    Ahead,
    Ended,
}

impl Journal {
    pub fn new(channel: Channel) -> Self {
        Self { channel }
    }

    pub fn sends_messages(&self) -> bool {
        self.channel.assignment().sends_messages
    }

    pub async fn steer(&self, turn: &mut Turn) -> Result<Course, AgentError> {
        if self.channel.assignment().isolated {
            return Ok(Course::Ahead);
        }

        let receipt = self.channel.send(Progress::Steer).await?;

        if !receipt.steering.is_empty() {
            turn.steer(receipt.steering);
        }

        Ok(if receipt.ended { Course::Ended } else { Course::Ahead })
    }

    pub fn tell(&self, reply: &[AssistantContent]) {
        let narrator = self.channel.narrator();

        for text in reply.iter().filter_map(AssistantContent::as_text) {
            narrator.start_text();
            narrator.write(text);
        }
    }

    pub fn start(&self, call: &ToolCall) {
        let arguments = Value::Object(call.arguments.clone());
        self.channel.narrator().start_tool(&call.id, &call.name, detail(&arguments));
    }

    pub fn finish(&self, call: &ToolCall, succeeded: bool) {
        self.channel.narrator().finish_tool(&call.id, succeeded);
    }

    pub async fn checkpoint(&self, turn: &Turn, ledger: &Ledger) -> Result<(), AgentError> {
        let checkpoint = serde_json::to_value(turn.checkpoint(ledger.spent().await))?;
        self.channel.send(Progress::Checkpoint(checkpoint)).await?;
        Ok(())
    }
}
