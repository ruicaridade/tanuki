use tanuki_protocol::{Progress, TurnUsage};
use tokio::sync::Mutex;

use super::error::AgentError;
use super::messages::ModelResponse;
use crate::channel::Channel;
use crate::models::Pricing;

pub struct Ledger {
    channel: Channel,
    pricing: Pricing,
    spent: Mutex<TurnUsage>,
}

impl Ledger {
    pub fn new(channel: Channel, pricing: Pricing, spent: TurnUsage) -> Self {
        Self {
            channel,
            pricing,
            spent: Mutex::new(spent),
        }
    }

    pub async fn spent(&self) -> TurnUsage {
        *self.spent.lock().await
    }

    pub async fn request(&self) -> Result<(), AgentError> {
        let limit = u64::from(self.channel.assignment().request_limit);
        if self.spent().await.requests >= limit {
            return Err(AgentError::RequestLimit(limit));
        }

        self.channel.send(Progress::Request).await?;
        Ok(())
    }

    pub async fn record(&self, response: &ModelResponse) -> Result<(), AgentError> {
        let mut usage = TurnUsage {
            requests: 1,
            ..response.usage.clone().into()
        };
        let mut spent = self.spent.lock().await;
        *spent = *spent + usage;
        drop(spent);

        usage.tool_calls = response.calls().count() as u64;
        usage.cost_usd = self.pricing.cost(&self.channel.assignment().model, &usage);
        self.channel.send(Progress::UsageUpdated(usage)).await?;
        Ok(())
    }

    pub async fn count_tool_call(&self) {
        self.spent.lock().await.tool_calls += 1;
    }
}
