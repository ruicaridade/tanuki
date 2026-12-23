use tanuki_protocol::Progress;

use super::error::AgentError;
use super::history::History;
use super::ledger::Ledger;
use crate::channel::Channel;

pub struct Journal {
    channel: Channel,
}

impl Journal {
    pub fn new(channel: Channel) -> Self {
        Self { channel }
    }

    pub async fn steer(&self, history: &mut History) -> Result<(), AgentError> {
        if self.channel.assignment().isolated {
            return Ok(());
        }

        let steering = self.channel.send(Progress::Steer).await?.steering;
        if !steering.is_empty() {
            history.steer(steering);
        }
        Ok(())
    }

    pub async fn checkpoint(&self, history: &mut History, ledger: &Ledger) -> Result<(), AgentError> {
        let state = history.checkpoint(ledger.spent().await)?;
        self.channel.send(Progress::Checkpoint(state)).await?;
        Ok(())
    }
}
