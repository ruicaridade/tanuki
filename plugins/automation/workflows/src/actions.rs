use tanuki::prelude::*;
use tanuki::queries::bot as bots;
use tanuki::schema::workflow::WorkflowInvocation;

use crate::code::CodeExecutor;
use crate::events::{ActionRequested, BlockReason, NotificationDelivered};
use crate::gate::{RunningWorkflow, WorkflowGate};
use crate::open_scope;
use crate::results::StepResults;
use crate::schema::{OutputDelivery, OutputStep, WorkflowStep};

struct PreparedAction {
    workflow: RunningWorkflow,
    user_id: Uuid,
    invocation: WorkflowInvocation,
}

#[derive(Service)]
pub struct StepActions {
    events: EventSink,
    context: Dep<Context>,
    gate: Dep<WorkflowGate>,
    results: Dep<StepResults>,
    code: Dep<CodeExecutor>,
}

impl StepActions {
    pub async fn run_code(&self, action: &On<ActionRequested>) -> Result {
        let Some(PreparedAction { workflow, invocation, .. }) = self.prepare(action).await? else {
            return Ok(());
        };
        let Some(WorkflowStep::Code(code)) = workflow.graph.find(&action.step.step_id) else {
            return Ok(());
        };

        let subscription = &workflow.subscription;
        let permitted = self.reaches_outside(&subscription.event_type)
            && self.gate.is_created_by_admin(subscription).await?;
        let result = if permitted { self.code.run(code, &invocation.inputs).await? } else { None };
        let step = action.step.clone();

        match result {
            Some(result) => self.results.complete(step, subscription.bot_id, action.id(), Some(result)).await,
            None => self.results.block(step, subscription.bot_id, BlockReason::CodeUnavailable).await,
        }
    }

    pub async fn deliver(&self, action: &On<ActionRequested>) -> Result {
        let Some(prepared) = self.prepare(action).await? else {
            return Ok(());
        };
        let Some(WorkflowStep::Output(output)) = prepared.workflow.graph.find(&action.step.step_id) else {
            return Ok(());
        };

        let bot_id = prepared.workflow.subscription.bot_id;
        let step = action.step.clone();
        let title = if output.title.is_empty() { &prepared.workflow.title } else { output.title.as_str() };
        let invocation = WorkflowInvocation { title: title.to_owned(), ..prepared.invocation };

        match output.delivery {
            OutputDelivery::Origin => return Ok(()),
            OutputDelivery::Plugin => {
                let Some(request) = self.plan(&prepared.workflow, output, &invocation).await? else {
                    return self.results.block(step, bot_id, BlockReason::Undeliverable).await;
                };

                let confirmed = self.find_action(output).is_some_and(|action| action.receipt().is_some());
                self.events.emit(request).await?;

                if confirmed {
                    return Ok(());
                }
            }
            OutputDelivery::Notification => {
                let notification = NotificationDelivered {
                    user_id: prepared.user_id,
                    bot_id,
                    workflow_id: step.workflow_id,
                    watchdog: false,
                    outage: false,
                    title: invocation.title.clone(),
                    text: invocation.text(false)?,
                };
                self.events.emit(notification.keyed(step.key(NotificationDelivered::NAME))).await?;
            }
            OutputDelivery::Activity => {}
        }

        self.results.complete(step, bot_id, action.id(), Some(invocation.result()?)).await
    }

    async fn prepare(&self, action: &On<ActionRequested>) -> Result<Option<PreparedAction>> {
        let step = &action.step;
        let Some(workflow) = self.gate.find(step.workflow_id).await? else {
            return Ok(None);
        };

        let bot_id = workflow.subscription.bot_id;
        let refusal = self.gate.find_refusal(&workflow, None).await?;
        let (None, Some(user_id)) = (refusal, workflow.subscription.created_by_user_id) else {
            let reason = refusal.unwrap_or(BlockReason::AccessDenied);
            self.results.block(step.clone(), bot_id, reason).await?;
            return Ok(None);
        };

        let inputs = workflow.graph.find(&step.step_id).map(WorkflowStep::inputs).unwrap_or_default();
        let Some(invocation) = self.results.resolve(step, inputs, &action.result_ids).await? else {
            self.results.block(step.clone(), bot_id, BlockReason::InputUnavailable).await?;
            return Ok(None);
        };

        Ok(Some(PreparedAction { workflow, user_id, invocation }))
    }

    async fn plan(
        &self,
        workflow: &RunningWorkflow,
        output: &OutputStep,
        invocation: &WorkflowInvocation,
    ) -> Result<Option<Occurrence>> {
        let event_type = &workflow.subscription.event_type;
        let needs_receipt = workflow.graph.has_children(&output.id);
        let action = self.find_action(output).filter(|action| !needs_receipt || action.receipt().is_some());

        let (Some(action), Some(observer)) = (action, self.context.registry.observer(event_type)) else {
            return Ok(None);
        };
        if !observer.supports_external_delivery() || invocation.text(false)?.trim().is_empty() {
            return Ok(None);
        }

        let scope = open_scope(&self.context, &self.events);
        let bot = bots::find_bot_by_id(scope.db(), workflow.subscription.bot_id).await?;
        let origin = self.events.get(invocation.step.run_id).await?;
        let (Some(bot), Some(origin)) = (bot, origin.filter(|origin| origin.name() == event_type)) else {
            return Ok(None);
        };

        if let Some(signal) = origin.on::<dyn WorkflowSignal>()
            && !self.gate.is_connected(&signal, bot.id).await?
        {
            return Ok(None);
        }

        let source = observer.related_event(&scope, &origin, &bot).await?;
        let mut request =
            action.plan_action(&scope, &bot, &output.target, invocation, source.as_ref()).await?;

        if let Some(request) = &mut request {
            request.envelope.key = Some(invocation.step.key(request.name()));
        }

        Ok(request)
    }

    fn find_action(&self, output: &OutputStep) -> Option<&dyn WorkflowAction> {
        self.context.registry.find(&output.plugin)?.workflow_action()
    }

    fn reaches_outside(&self, event_type: &str) -> bool {
        let observer = self.context.registry.observer(event_type);
        observer.is_some_and(|observer| observer.supports_external_delivery())
    }
}
