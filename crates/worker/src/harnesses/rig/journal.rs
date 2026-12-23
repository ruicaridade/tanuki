use tanuki_protocol::Progress;

use super::error::AgentError;
use super::ledger::Ledger;
use super::turn::Turn;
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

    pub async fn checkpoint(&self, turn: &Turn, ledger: &Ledger) -> Result<(), AgentError> {
        let checkpoint = serde_json::to_value(turn.checkpoint(ledger.spent().await))?;
        self.channel.send(Progress::Checkpoint(checkpoint)).await?;
        Ok(())
    }
}
