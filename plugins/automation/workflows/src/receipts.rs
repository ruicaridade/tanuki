use tanuki::prelude::*;
use tanuki::schema::workflow::{StepId, WorkflowStepRun};

use crate::events::{ActionKind, ActionRequested};
use crate::queries;
use crate::results::StepResults;
use crate::schema::{OutputDelivery, OutputStep};

#[derive(Service)]
pub struct Receipts {
    events: EventSink,
    context: Dep<Context>,
    results: Dep<StepResults>,
}

impl Receipts {
    pub async fn confirm(&self, receipt: &On<dyn WorkflowReceipt>) -> Result {
        let request = match receipt.envelope().causation_id {
            Some(request_id) => self.events.get(request_id).await?,
            None => None,
        };
        let Some(request) = request else {
            return Ok(());
        };

        let confirmed = match request.on::<BotTurnCompleted>() {
            Some(turn) => self.find_reply(receipt, &turn).await?,
            None => self.find_delivery(receipt, &request).await?,
        };
        let Some(step) = confirmed else {
            return Ok(());
        };

        let result = receipt.workflow_result()?;
        self.results.complete(step, receipt.bot_id(), receipt.id(), Some(result)).await
    }

    async fn find_reply(
        &self,
        receipt: &On<dyn WorkflowReceipt>,
        turn: &On<BotTurnCompleted>,
    ) -> Result<Option<WorkflowStepRun>> {
        let answered = &turn.turn;
        let plugin = answered.origin_plugin.as_deref().and_then(|name| self.context.registry.find(name));
        let expected = plugin.and_then(|plugin| plugin.reply_channel()?.receipt());

        if answered.delivery != TurnDelivery::Origin
            || turn.silent
            || answered.bot_id != receipt.bot_id()
            || !is_expected(receipt, expected)
        {
            return Ok(None);
        }

        let Some(answered) = self.results.locate(turn).await? else {
            return Ok(None);
        };
        let is_reply = |output: &OutputStep| output.delivery == OutputDelivery::Origin;
        let reply = self.find_output(answered.workflow_id, receipt.bot_id(), is_reply).await?;

        Ok(reply.map(|reply| answered.step(reply.id)))
    }

    async fn find_delivery(
        &self,
        receipt: &On<dyn WorkflowReceipt>,
        request: &Occurrence,
    ) -> Result<Option<WorkflowStepRun>> {
        let action = match request.envelope.causation_id {
            Some(action_id) => self.events.get_as::<ActionRequested>(action_id).await?,
            None => None,
        };
        let Some(action) = action.filter(|action| {
            action.kind == ActionKind::Output
                && request.envelope.key.as_deref() == Some(&*action.step.key(request.name()))
        }) else {
            return Ok(None);
        };

        let step_id: &StepId = &action.step.step_id;
        let is_target =
            |output: &OutputStep| output.id == *step_id && output.delivery == OutputDelivery::Plugin;
        let output = self.find_output(action.step.workflow_id, receipt.bot_id(), is_target).await?;
        let expected = output
            .and_then(|output| self.context.registry.find(&output.plugin)?.workflow_action()?.receipt());

        Ok(is_expected(receipt, expected).then(|| action.step.clone()))
    }

    async fn find_output(
        &self,
        workflow_id: Uuid,
        bot_id: Uuid,
        wanted: impl Fn(&OutputStep) -> bool + Send,
    ) -> Result<Option<OutputStep>> {
        let definition = queries::find_definition(self.events.db(), workflow_id).await?;
        let definition = definition.filter(|definition| definition.bot_id == bot_id);

        Ok(definition
            .and_then(|definition| definition.graph()?.outputs().find(|output| wanted(output)).cloned()))
    }
}

fn is_expected(receipt: &On<dyn WorkflowReceipt>, expected: Option<&Kind>) -> bool {
    expected.is_some_and(|kind| kind.name == receipt.occurrence().name())
}
