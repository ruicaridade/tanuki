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

        let Some(step) = self.find_delivery(receipt, &request).await? else {
            return Ok(());
        };

        let result = receipt.workflow_result()?;
        self.results.complete(step, receipt.bot_id(), receipt.id(), Some(result)).await
    }

    pub async fn confirm_reply(&self, posted: &On<BotReplyPosted>) -> Result {
        let message = match posted.envelope().causation_id {
            Some(message_id) => self.events.get_as::<BotMessageRequested>(message_id).await?,
            None => None,
        };
        let request_id = message.and_then(|message| message.envelope().causation_id);
        let completed = match request_id {
            Some(request_id) => self.events.list_caused::<BotTurnCompleted>(request_id).await?.pop(),
            None => None,
        };
        let Some(turn) = completed else {
            return Ok(());
        };
        let Some(answered) = self.results.locate(&turn).await?.filter(|answered| answered.step_id.is_none())
        else {
            return Ok(());
        };

        let is_reply = |output: &OutputStep| output.delivery == OutputDelivery::Origin;

        match self.find_output(answered.workflow_id, turn.turn.bot_id, is_reply).await? {
            Some(reply) => self.finish_reply(&turn, answered.step(reply.id)).await,
            None => Ok(()),
        }
    }

    pub async fn finish_reply(&self, turn: &On<BotTurnCompleted>, step: WorkflowStepRun) -> Result {
        let bot_id = turn.turn.bot_id;
        let sent = match turn.envelope().causation_id {
            Some(request_id) => self.events.list_caused::<BotMessageRequested>(request_id).await?,
            None => Vec::new(),
        };
        let last = sent.into_iter().rfind(|message| message.answered().is_some());

        let Some(last) = last else {
            return if turn.silent || turn.delivered {
                self.results.skip(step, bot_id).await
            } else {
                Ok(())
            };
        };

        if !self.events.exists_caused(last.id(), &[BotReplyPosted::NAME]).await? {
            return Ok(());
        }

        match self.find_receipt(turn, last.id()).await? {
            Some(receipt) => {
                let result = receipt.workflow_result()?;
                self.results.complete(step, bot_id, receipt.id(), Some(result)).await
            }
            None => self.results.complete(step, bot_id, turn.id(), None).await,
        }
    }

    async fn find_receipt(
        &self,
        turn: &BotTurnCompleted,
        message_id: Uuid,
    ) -> Result<Option<On<dyn WorkflowReceipt>>> {
        let plugin = turn.turn.origin_plugin.as_deref().and_then(|name| self.context.registry.find(name));
        let Some(expected) = plugin.and_then(|plugin| plugin.reply_channel()?.receipt()) else {
            return Ok(None);
        };

        let receipts = self.events.log().list_caused(self.events.db(), message_id, expected.name).await?;
        Ok(receipts.iter().find_map(Occurrence::on))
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
