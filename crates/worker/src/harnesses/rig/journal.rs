use rig_core::message::{AssistantContent, ToolCall};
use tanuki_protocol::Progress;

use super::error::AgentError;
use super::ledger::Ledger;
use super::turn::Turn;
use crate::activity::detail;
use crate::channel::Channel;

pub struct Journal {
    channel: Channel,
}

impl Journal {
    pub fn new(channel: Channel) -> Self {
        Self { channel }
    }

    pub async fn steer(&self, turn: &mut Turn) -> Result<(), AgentError> {
        if self.channel.assignment().isolated {
            return Ok(());
        }

        let steering = self.channel.send(Progress::Steer).await?.steering;
        if steering.is_empty() { Ok(()) } else { turn.steer(steering) }
    }

    pub fn tell(&self, reply: &[AssistantContent]) {
        let narrator = self.channel.narrator();

        for content in reply {
            if let AssistantContent::Text(said) = content {
                narrator.start_text();
                narrator.write(&said.text);
            }
        }
    }

    pub fn start(&self, call: &ToolCall) {
        let function = &call.function;
        let arguments = serde_json::from_str(&function.arguments_json()).unwrap_or_default();
        self.channel.narrator().start_tool(
            call.id.wire().as_ref(),
            function.name.as_str(),
            detail(&arguments),
        );
    }

    pub fn finish(&self, call: &ToolCall, succeeded: bool) {
        self.channel.narrator().finish_tool(call.id.wire().as_ref(), succeeded);
    }

    pub async fn checkpoint(&self, turn: &Turn, ledger: &Ledger) -> Result<(), AgentError> {
        let checkpoint = serde_json::to_value(turn.checkpoint(ledger.spent().await))?;
        self.channel.send(Progress::Checkpoint(checkpoint)).await?;
        Ok(())
    }
}
