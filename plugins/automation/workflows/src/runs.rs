use std::collections::{BTreeMap, HashSet};

use tanuki::clock::iso_format;
use tanuki::prelude::*;
use tanuki::queries::subscription as subscriptions;
use tanuki::schema::workflow::{StepId, WorkflowStepRun};

use crate::events::{
    ActionRequested, BlockReason, NotificationDelivered, StepBlocked, StepCompleted, StepSkipped,
};
use crate::queries;
use crate::revisions::SavedWorkflow;
use crate::schema::{OutputDelivery, WorkflowStep};
use crate::triggers::{self, TriggerFields};

#[derive(Clone, Debug, PartialEq)]
pub struct StepOutcome {
    pub step_id: StepId,
    pub state: &'static str,
    pub text: String,
    pub receipt: Option<String>,
    pub delivers: bool,
}

#[derive(Clone, Debug)]
pub struct RunTrace {
    pub trigger: &'static str,
    pub matched: bool,
    pub fields: TriggerFields,
    pub steps: Vec<StepOutcome>,
}

#[derive(Service)]
pub struct WorkflowRuns {
    db: Db,
    events: EventSink,
}

impl WorkflowRuns {
    pub async fn confirmed(
        &self,
        workflow_id: Uuid,
        run_id: Uuid,
        step_ids: &[StepId],
    ) -> Result<HashSet<StepId>> {
        let keys = step_ids.iter().map(|step_id| {
            let run = WorkflowStepRun { workflow_id, run_id, step_id: step_id.clone() };
            (run.key(StepCompleted::NAME), step_id.clone())
        });
        self.list_recorded(keys.collect()).await
    }

    pub async fn unfinished(&self, workflow: &SavedWorkflow, run_id: Uuid) -> Result<Option<StepId>> {
        let Some(graph) = &workflow.graph else {
            return Ok(None);
        };

        let steps = || graph.steps().iter().filter(|step| step.connection().is_some()).map(WorkflowStep::id);
        let keys = steps().flat_map(|step_id| {
            let run = WorkflowStepRun { workflow_id: workflow.id, run_id, step_id: step_id.clone() };
            [StepCompleted::NAME, StepSkipped::NAME].map(|outcome| (run.key(outcome), step_id.clone()))
        });
        let finished = self.list_recorded(keys.collect()).await?;

        Ok(steps().find(|step_id| !finished.contains(*step_id)).cloned())
    }

    pub async fn trace(&self, workflow: &SavedWorkflow, origin: &Occurrence) -> Result<RunTrace> {
        let mut fields = triggers::read_fields(origin)?;
        let timer = origin.on::<dyn TimedTrigger>();

        if let Some(timer) = &timer {
            let timing = [
                ("cron", timer.cron().into()),
                ("at", iso_format(&timer.at()).into()),
                ("timezone", timer.timezone().into()),
                ("manual", timer.manual().into()),
            ];
            fields.retain(|(field, _)| timing.iter().all(|(timed, _)| timed != field));
            fields.extend(timing.map(|(field, value)| (field.to_owned(), value)));
        }

        let live = subscriptions::find_subscription(&self.db, workflow.id).await?;
        let matched = match &live {
            _ if timer.is_some() => true,
            Some(live) => triggers::matches(origin, live)?,
            None => false,
        };
        let mut steps = Vec::new();

        for step in workflow.graph.iter().flat_map(|graph| graph.steps()) {
            let run =
                WorkflowStepRun { workflow_id: workflow.id, run_id: origin.id(), step_id: step.id().clone() };
            steps.extend(self.find_outcome(&run, step).await?);
        }

        Ok(RunTrace { trigger: origin.name(), matched, fields, steps })
    }

    async fn list_recorded(&self, steps: BTreeMap<String, StepId>) -> Result<HashSet<StepId>> {
        let keys: Vec<_> = steps.keys().cloned().collect();
        let recorded = queries::list_event_keys(&self.db, &keys).await?;
        Ok(recorded.iter().filter_map(|key| steps.get(key).cloned()).collect())
    }

    async fn find_outcome(&self, run: &WorkflowStepRun, step: &WorkflowStep) -> Result<Option<StepOutcome>> {
        let reached = |state, text| StepOutcome {
            step_id: step.id().clone(),
            state,
            text,
            receipt: None,
            delivers: false,
        };

        if let Some(blocked) = self.find::<StepBlocked>(run).await? {
            return Ok(Some(reached(StepBlocked::NAME, self.explain(&blocked).await?)));
        }
        if self.find::<StepSkipped>(run).await?.is_some() {
            return Ok(Some(reached(StepSkipped::NAME, String::new())));
        }

        let Some(completed) = self.find::<StepCompleted>(run).await? else {
            return Ok(None);
        };
        let source = self.events.get(completed.result_id).await?;
        let answer = source.as_ref().and_then(|source| source.on::<BotTurnCompleted>());
        let text = match (&completed.result, answer) {
            (Some(result), _) => result.text.clone(),
            (None, Some(answer)) => answer.text.clone(),
            (None, None) => String::new(),
        };
        let outcome = reached(StepCompleted::NAME, text);
        let WorkflowStep::Output(output) = step else {
            return Ok(Some(outcome));
        };

        let receipt = match output.delivery {
            OutputDelivery::Notification => {
                self.find::<NotificationDelivered>(run).await?.map(|found| found.occurrence().clone())
            }
            _ => source.filter(|source| !source.is::<ActionRequested>()),
        };
        let receipt = receipt.map(|receipt| format!("{} {}", receipt.name(), receipt.id()));

        Ok(Some(StepOutcome { receipt, delivers: true, ..outcome }))
    }

    async fn find<E: Event>(&self, run: &WorkflowStepRun) -> Result<Option<On<E>>> {
        let marker = self.events.log().find(&self.db, &run.key(E::NAME)).await?;
        Ok(marker.and_then(|marker| marker.on()))
    }

    async fn explain(&self, blocked: &On<StepBlocked>) -> Result<String> {
        if let (Some(BlockReason::UndeclaredLabel), Some(answer_id)) =
            (blocked.reason, blocked.envelope().causation_id)
            && let Some(answer) = self.events.get_as::<BotTurnCompleted>(answer_id).await?
        {
            return Ok(answer.text.clone());
        }

        Ok(blocked.reason.map(|reason| reason.to_string()).unwrap_or_default())
    }
}
