use rig_core::completion::CompletionResponse;
use rig_core::message::AssistantContent;
use tanuki_protocol::{Progress, TurnUsage};
use tokio::sync::Mutex;

use super::error::AgentError;
use crate::channel::Channel;
use crate::models::{ChatModel, Pricing};

pub struct Ledger {
    channel: Channel,
    model: ChatModel,
    pricing: Pricing,
    spent: Mutex<TurnUsage>,
}

impl Ledger {
    pub fn new(channel: Channel, model: ChatModel, pricing: Pricing, spent: TurnUsage) -> Self {
        Self { channel, model, pricing, spent: Mutex::new(spent) }
    }

    pub async fn spent(&self) -> TurnUsage {
        *self.spent.lock().await
    }

    pub async fn request(&self) -> Result<(), AgentError> {
        let limit = u64::from(self.channel.assignment().request_limit.get());
        if self.spent().await.requests >= limit {
            return Err(AgentError::RequestLimit(limit));
        }

        self.channel.send(Progress::Request).await?;
        Ok(())
    }

    pub async fn record(&self, reply: &CompletionResponse) -> Result<(), AgentError> {
        let mut usage = TurnUsage {
            requests: 1,
            input_tokens: reply.usage.input_tokens.unwrap_or_default(),
            cache_read_tokens: reply.usage.cached_input_tokens.unwrap_or_default(),
            cache_write_tokens: reply.usage.cache_creation_input_tokens.unwrap_or_default(),
            output_tokens: reply.usage.output_tokens.unwrap_or_default(),
            ..TurnUsage::ZERO
        };
        let mut spent = self.spent.lock().await;
        *spent = *spent + usage;
        drop(spent);

        usage.tool_calls = reply.choice.iter().filter_map(AssistantContent::as_tool_call).count() as u64;
        usage.cost_usd = self.pricing.cost(&self.model, &usage);
        self.channel.send(Progress::UsageUpdated(usage)).await?;
        Ok(())
    }

    pub async fn count_tool_call(&self) {
        self.spent.lock().await.tool_calls += 1;
    }
}
