use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::prelude::*;
use tanuki::schema::workflow::{WorkflowResult, WorkflowStepRun};
use tanuki::services::Visibility;

use crate::events::{ActionKind, ActionRequested, BlockReason, StepReady};
use crate::gate::{RunningWorkflow, WorkflowGate};
use crate::results::{StepResults, in_same_run};
use crate::schema::{AgentStep, OutputDelivery, WorkflowStep};
use crate::triggers;

#[derive(Service)]
pub struct WorkflowExecution {
    events: EventSink,
    context: Dep<Context>,
    gate: Dep<WorkflowGate>,
    results: Dep<StepResults>,
    visibility: Dep<dyn Visibility>,
}

impl WorkflowExecution {
    pub async fn start(&self, workflow: &RunningWorkflow, event: &Occurrence) -> Result {
        let RunningWorkflow { subscription, graph, .. } = workflow;

        if graph.direct() {
            let trigger = graph.trigger();
            let step = WorkflowStepRun {
                workflow_id: subscription.id,
                run_id: event.id(),
                step_id: trigger.id.clone(),
            };
            let result = WorkflowResult::text(introduce(trigger.text.as_deref(), event)?);
            return self.results.complete(step, subscription.bot_id, event.id(), Some(result)).await;
        }

        for agent in graph.roots() {
            let ready = StepReady {
                trigger_type: Some(event.name().to_owned()),
                trigger_details: Some(triggers::describe(event)?),
                ..prepare(subscription.id, event.id(), agent, Vec::new())
            };
            self.request(ready, agent).await?;
        }

        Ok(())
    }

    pub async fn start_branches(&self, request: &On<BotTurnRequested>) -> Result {
        let workflow = match request.subscription_id {
            Some(workflow_id) => self.gate.find(workflow_id).await?,
            None => None,
        };
        let Some(workflow) = workflow.filter(|workflow| workflow.graph.roots().nth(1).is_some()) else {
            return Ok(());
        };

        let workflow_id = workflow.subscription.id;
        let run_id = request.turn.origin_event_id;
        let refusal = self.gate.find_refusal(&workflow, None).await?;

        for agent in workflow.graph.roots().skip(1) {
            match refusal {
                Some(reason) => {
                    let step = WorkflowStepRun { workflow_id, run_id, step_id: agent.id.clone() };
                    self.results.block(step, agent.bot_id, reason).await?;
                }
                None => self.request(prepare(workflow_id, run_id, agent, Vec::new()), agent).await?,
            }
        }

        Ok(())
    }

    pub async fn finish_turn(&self, turn: &On<BotTurnCompleted>) -> Result {
        let Some(answered) = self.results.locate(turn).await? else {
            return Ok(());
        };
        let Some(workflow) = self.gate.find(answered.workflow_id).await? else {
            return Ok(());
        };

        let graph = &workflow.graph;
        let bot_id = turn.turn.bot_id;
        let agent = match &answered.step_id {
            Some(step_id) => graph.agents().find(|agent| agent.id == *step_id),
            None if graph.direct() => None,
            None => graph.roots().next(),
        };
        let Some(agent) = agent.filter(|agent| agent.bot_id == bot_id) else {
            return Ok(());
        };

        let step = answered.step(agent.id.clone());
        let undeclared =
            !agent.examples.is_empty() && agent.examples.iter().all(|example| *example.expected != turn.text);
        let refusal = self.gate.find_refusal(&workflow, None).await?;

        if let Some(reason) = refusal.or(undeclared.then_some(BlockReason::UndeclaredLabel)) {
            return self.results.block(step, bot_id, reason).await;
        }

        self.results.complete(step.clone(), bot_id, turn.id(), None).await?;

        match graph.reply().filter(|_| answered.step_id.is_none()) {
            Some(reply) => self.finish_reply(turn, in_same_run(&step, &reply.id)).await,
            None => Ok(()),
        }
    }

    pub async fn advance(&self, finished: &WorkflowStepRun) -> Result {
        let Some(workflow) = self.gate.find_locked(finished.workflow_id).await? else {
            return Ok(());
        };

        let RunningWorkflow { subscription, graph, .. } = &workflow;
        let refusal = self.gate.find_refusal(&workflow, None).await?;

        for target in graph.children(&finished.step_id) {
            let step = in_same_run(finished, target.id());
            let Some(result_ids) = self.results.collect(graph, target, &step).await? else {
                continue;
            };

            if let Some(reason) = refusal {
                self.results.block(step, subscription.bot_id, reason).await?;
            } else if result_ids.iter().all(Option::is_none) {
                self.results.skip(step, actor_of(target, subscription.bot_id)).await?;
            } else {
                self.continue_with(&workflow, target, step, result_ids).await?;
            }
        }

        Ok(())
    }

    async fn continue_with(
        &self,
        workflow: &RunningWorkflow,
        target: &WorkflowStep,
        step: WorkflowStepRun,
        result_ids: Vec<Option<Uuid>>,
    ) -> Result {
        let owner = workflow.subscription.bot_id;

        let kind = match target {
            WorkflowStep::Agent(agent) => {
                if agent.bot_id != owner && self.is_private(step.run_id).await? {
                    return self.results.block(step, owner, BlockReason::PrivateConversation).await;
                }

                let ready = prepare(step.workflow_id, step.run_id, agent, result_ids);
                return self.request(ready, agent).await;
            }
            WorkflowStep::Code(_) => ActionKind::Code,
            WorkflowStep::Output(output) if output.delivery != OutputDelivery::Origin => ActionKind::Output,
            WorkflowStep::Output(_) | WorkflowStep::Trigger(_) => return Ok(()),
        };

        let key = step.key(ActionRequested::NAME);
        self.events.emit(ActionRequested { step, kind, result_ids }.keyed(key)).await?;
        Ok(())
    }

    async fn finish_reply(&self, turn: &On<BotTurnCompleted>, step: WorkflowStepRun) -> Result {
        let bot_id = turn.turn.bot_id;

        if turn.silent {
            return self.results.skip(step, bot_id).await;
        }

        let plugin = turn.turn.origin_plugin.as_deref().and_then(|name| self.context.registry.find(name));
        let channel = plugin.and_then(|plugin| plugin.reply_channel());

        if channel.is_some_and(|channel| channel.receipt().is_none()) {
            return self.results.complete(step, bot_id, turn.id(), None).await;
        }

        Ok(())
    }

    async fn is_private(&self, run_id: Uuid) -> Result<bool> {
        let Some(origin) = self.events.get(run_id).await? else {
            return Ok(true);
        };

        let conversation = origin.on::<dyn Conversational>().filter(|_| !origin.is::<dyn TimedTrigger>());
        let Some(conversation) = conversation else {
            return Ok(false);
        };

        let (key, actor) = (conversation.conversation_key(), conversation.memory_actor_id());
        Ok(self.visibility.settle_actor(&key, &actor).await? != PUBLIC_MEMORY_ACTOR)
    }

    async fn request(&self, ready: StepReady, agent: &AgentStep) -> Result {
        let id = ready.id;
        let key = format!("{}:{}:{}", StepReady::NAME, ready.run_id, ready.route);
        let draft = ready.keyed(key).identified(id);
        let draft = if agent.examples.is_empty() { draft } else { draft.isolated() };

        self.events.emit(draft).await?;
        Ok(())
    }
}

fn prepare(workflow_id: Uuid, run_id: Uuid, agent: &AgentStep, result_ids: Vec<Option<Uuid>>) -> StepReady {
    StepReady {
        id: Uuid::now_v7(),
        bot_id: agent.bot_id,
        workflow_id,
        run_id,
        step_id: agent.id.clone(),
        result_ids,
        route: format!("{workflow_id}:{}", agent.id),
        trigger_type: None,
        trigger_details: None,
    }
}

fn introduce(text: Option<&str>, event: &Occurrence) -> Result<String> {
    let text = match text {
        Some(text) => text.to_owned(),
        None => triggers::describe(event)?,
    };

    Ok(match event.on::<dyn WorkflowSignal>() {
        Some(signal) => text.replace("{event}", signal.message()),
        None => text,
    })
}

fn actor_of(step: &WorkflowStep, owner: Uuid) -> Uuid {
    match step {
        WorkflowStep::Agent(agent) => agent.bot_id,
        _ => owner,
    }
}
