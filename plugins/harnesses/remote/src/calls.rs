use std::time::Duration;

use tanuki::hooks::HookWaiting;
use tanuki::prelude::*;
use tanuki::schema::mcp::{McpCall, McpRequest, McpResponse};
use tanuki::turn::{ControlStopped, HarnessTurn};
use tokio::time::sleep;

use crate::dispatcher::Offer;
use crate::errors::{DispatchError, WorkerError};
use crate::record::TurnRecord;

const HOLD_LIMIT: Duration = Duration::from_secs(120);

pub struct ToolCalls<'a> {
    turn: &'a HarnessTurn,
    answered: Vec<(McpRequest, McpResponse)>,
}

impl<'a> ToolCalls<'a> {
    pub fn new(turn: &'a HarnessTurn) -> Self {
        Self { turn, answered: Vec::new() }
    }

    pub async fn answer(
        &mut self,
        request: McpRequest,
        offer: &Offer<'_>,
        record: &TurnRecord<'_>,
    ) -> Result<Option<McpResponse>> {
        if request.id.is_none() {
            return Ok(None);
        }

        let Some(call) = tool_call(&request) else {
            return self.turn.tools.answer(request).await;
        };

        if let Some((known, response)) = self.answered.iter().find(|(known, _)| known.id == request.id) {
            let repeated = *known == request;
            return if repeated {
                Ok(Some(response.clone()))
            } else {
                Err(WorkerError::MessageConflict.into())
            };
        }

        if record.state.is_null() || call.call_id().is_none() {
            return Err(DispatchError::Refused("A tool call needs a checkpoint and a call ID").into());
        }

        let response = self.run(&request, offer).await?;
        self.answered.extend(response.clone().map(|response| (request, response)));
        Ok(response)
    }

    async fn run(&self, request: &McpRequest, offer: &Offer<'_>) -> Result<Option<McpResponse>> {
        let (tools, journal) = (&self.turn.tools, &self.turn.journal);
        let before = journal.mark();

        let error = match tools.answer(request.clone()).await {
            Err(error) if error.is::<HookWaiting>() => error,
            answered => return answered,
        };
        let topic = error.find::<HookWaiting>().map(|waiting| waiting.topic.clone());
        let Some(ended) = topic.and_then(|topic| offer.wait_for(topic)) else {
            return Err(error);
        };

        journal.db().commit().await?;

        tokio::select! {
            biased;
            () = offer.lease.revoked.cancelled() => {
                return Err(ControlStopped::new("Worker registration revoked").into());
            }
            _ = ended => {}
            () = sleep(HOLD_LIMIT) => return Err(error),
        }

        journal.rewind(before);
        tools.answer(request.clone()).await
    }
}

fn tool_call(request: &McpRequest) -> Option<McpCall> {
    let called = request.method == "tools/call";
    called.then(|| serde_json::from_value(request.params.clone().into()).ok()).flatten()
}
