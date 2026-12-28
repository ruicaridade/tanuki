use tanuki::prelude::*;
use tanuki::schema::workflow::{StepId, WorkflowInput, WorkflowInvocation, WorkflowResult, WorkflowStepRun};

use crate::events::{BlockReason, StepBlocked, StepCompleted, StepReady, StepSkipped};
use crate::schema::{WorkflowGraph, WorkflowStep};
use crate::{queries, routing};

const MAX_INPUT_BYTES: usize = 1_048_576;
const TURN_SOURCES: [&str; 2] = ["workflows", "dashboard"];

pub struct AnsweredStep {
    pub workflow_id: Uuid,
    pub run_id: Uuid,
    pub step_id: Option<StepId>,
}

impl AnsweredStep {
    pub fn step(&self, step_id: StepId) -> WorkflowStepRun {
        WorkflowStepRun { workflow_id: self.workflow_id, run_id: self.run_id, step_id }
    }
}

pub fn in_same_run(run: &WorkflowStepRun, step_id: &StepId) -> WorkflowStepRun {
    WorkflowStepRun { step_id: step_id.clone(), ..run.clone() }
}

#[derive(Service)]
pub struct StepResults {
    events: EventSink,
}

impl StepResults {
    pub async fn complete(
        &self,
        step: WorkflowStepRun,
        bot_id: Uuid,
        result_id: Uuid,
        result: Option<WorkflowResult>,
    ) -> Result {
        let key = step.key(StepCompleted::NAME);
        self.events.emit(StepCompleted { bot_id, result_id, step: Some(step), result }.keyed(key)).await?;
        Ok(())
    }

    pub async fn skip(&self, step: WorkflowStepRun, bot_id: Uuid) -> Result {
        let key = step.key(StepSkipped::NAME);
        self.events.emit(StepSkipped { bot_id, step }.keyed(key)).await?;
        Ok(())
    }

    pub async fn block(&self, step: WorkflowStepRun, bot_id: Uuid, reason: BlockReason) -> Result {
        let key = step.key(StepBlocked::NAME);
        let WorkflowStepRun { workflow_id, run_id, step_id } = step;
        let blocked =
            StepBlocked { bot_id, step_id, workflow_id, run_id: Some(run_id), reason: Some(reason) };

        self.events.emit(blocked.keyed(key)).await?;
        Ok(())
    }

    pub async fn locate(&self, turn: &On<BotTurnCompleted>) -> Result<Option<AnsweredStep>> {
        let request = match turn.envelope().causation_id {
            Some(request_id) => self.events.get_as::<BotTurnRequested>(request_id).await?,
            None => None,
        };
        let Some((request, workflow_id)) = request.and_then(|request| {
            let workflow_id = request.subscription_id?;
            Some((request, workflow_id))
        }) else {
            return Ok(None);
        };

        let run_id = request.turn.origin_event_id;
        let source = request.turn.origin_plugin.as_deref().unwrap_or_default();

        if !TURN_SOURCES.contains(&source) {
            return Ok(Some(AnsweredStep { workflow_id, run_id, step_id: None }));
        }

        let ready = self.events.get_as::<StepReady>(run_id).await?;
        Ok(ready.map(|ready| AnsweredStep {
            workflow_id: ready.workflow_id,
            run_id: ready.run_id,
            step_id: Some(ready.step_id.clone()),
        }))
    }

    pub async fn collect(
        &self,
        graph: &WorkflowGraph,
        target: &WorkflowStep,
        step: &WorkflowStepRun,
    ) -> Result<Option<Vec<Option<Uuid>>>> {
        let mut result_ids = Vec::new();

        for source in target.inputs() {
            let parent = in_same_run(step, source);
            let Some(completed) = self.find::<StepCompleted>(&parent).await? else {
                if self.find::<StepSkipped>(&parent).await?.is_none() {
                    return Ok(None);
                }

                result_ids.push(None);
                continue;
            };

            let mut passes = true;

            if let Some(condition) = target.condition(source) {
                let Some(result) = self.read_marker(&completed, &parent).await? else {
                    return Ok(None);
                };
                passes = routing::matches(graph, source, condition, &result);
            }

            let result_id = if completed.step.is_some() { completed.id() } else { completed.result_id };
            result_ids.push(passes.then_some(result_id));
        }

        Ok(Some(result_ids))
    }

    pub async fn resolve(
        &self,
        step: &WorkflowStepRun,
        inputs: &[StepId],
        result_ids: &[Option<Uuid>],
    ) -> Result<Option<WorkflowInvocation>> {
        if result_ids.len() != inputs.len() || result_ids.iter().all(Option::is_none) {
            return Ok(None);
        }

        let mut resolved = Vec::new();
        let mut size = 0;

        for (source, result_id) in inputs.iter().zip(result_ids) {
            let Some(result_id) = result_id else {
                continue;
            };
            let Some(result) = self.read(*result_id, &in_same_run(step, source)).await? else {
                return Ok(None);
            };

            let input = WorkflowInput { step_id: source.clone(), result };
            size += serde_json::to_vec(&input)?.len();

            if size > MAX_INPUT_BYTES {
                return Ok(None);
            }

            resolved.push(input);
        }

        Ok(Some(WorkflowInvocation { title: String::new(), step: step.clone(), inputs: resolved }))
    }

    pub async fn for_agent(&self, ready: &StepReady) -> Result<Option<WorkflowInvocation>> {
        let definition = queries::find_definition(self.events.db(), ready.workflow_id).await?;
        let agent = definition.as_ref().and_then(|definition| {
            definition
                .graph()?
                .agents()
                .find(|agent| agent.id == ready.step_id && agent.bot_id == ready.bot_id)
        });

        match agent {
            Some(agent) => self.resolve(&ready.step(), &agent.connection.inputs, &ready.result_ids).await,
            None => Ok(None),
        }
    }

    async fn find<E: Event>(&self, step: &WorkflowStepRun) -> Result<Option<On<E>>> {
        let marker = self.events.log().find(self.events.db(), &step.key(E::NAME)).await?;
        Ok(marker.and_then(|marker| marker.on()))
    }

    async fn read_marker(
        &self,
        completed: &StepCompleted,
        parent: &WorkflowStepRun,
    ) -> Result<Option<WorkflowResult>> {
        match &completed.result {
            Some(result) => Ok(Some(result.clone())),
            None => self.read(completed.result_id, parent).await,
        }
    }

    async fn read(&self, result_id: Uuid, parent: &WorkflowStepRun) -> Result<Option<WorkflowResult>> {
        let Some(mut source) = self.events.get(result_id).await? else {
            return Ok(None);
        };

        if let Some(completed) = source.on::<StepCompleted>() {
            if completed.step.as_ref() != Some(parent) {
                return Ok(None);
            }
            if let Some(result) = &completed.result {
                return Ok(Some(result.clone()));
            }

            match self.events.get(completed.result_id).await? {
                Some(answer) => source = answer,
                None => return Ok(None),
            }
        }

        Ok(source.on::<BotTurnCompleted>().map(|turn| WorkflowResult::text(turn.text.as_str())))
    }
}
