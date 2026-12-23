use chrono::{DateTime, TimeDelta, Utc};
use tanuki::clock::iso_format;
use tanuki::prelude::*;
use tanuki_schedules::events::{ScheduleTriggered, trigger_key};
use tanuki_workflows::events::{ActionRequested, BlockReason, StepBlocked, StepReady};
use tanuki_workflows::revisions::{SavedWorkflow, WorkflowRevisions};
use tanuki_workflows::runs::WorkflowRuns;

use crate::events::{
    FailureDetected, Incident, RecoveryEvent, RepairApplied, RepairDeferred, RepairVerified,
    RunCheckRequested, RunInspected, ScheduleCheckRequested, is_settled,
};
use crate::policy::MaintenancePolicy;
use crate::reviews::Reviews;
use crate::schema::{EffectComparison, RunEvidence};
use crate::verification::{self, Comparison};
use crate::{evidence, queries};

const RECENT_REPAIR: TimeDelta = TimeDelta::days(1);

struct DueRun {
    workflow: SavedWorkflow,
    user_id: Uuid,
    occurrence: String,
    origin: Option<Occurrence>,
    at: Option<DateTime<Utc>>,
}

struct Problem {
    failure: String,
    behavioural: bool,
}

impl Problem {
    fn operational(failure: impl Into<String>) -> Self {
        Self { failure: failure.into(), behavioural: false }
    }

    fn behavioural(failure: impl Into<String>) -> Self {
        Self { failure: failure.into(), behavioural: true }
    }
}

enum Judgement {
    Settled,
    Open(EffectComparison),
    Failed(Problem),
}

#[derive(Service)]
pub struct Watchdog {
    db: Db,
    events: EventSink,
    policy: Dep<MaintenancePolicy>,
    reviews: Dep<Reviews>,
    revisions: Dep<WorkflowRevisions>,
    runs: Dep<WorkflowRuns>,
}

impl Watchdog {
    pub async fn check_schedule(&self, check: &ScheduleCheckRequested) -> Result {
        let key = trigger_key(check.subscription_id, check.at);
        let origin = self.events.log().find(&self.db, &key).await?;
        self.inspect(check.subscription_id, origin, Some(check.at), None).await
    }

    pub async fn check_run(&self, check: &RunCheckRequested) -> Result {
        if let Some(request_id) = check.request_id
            && queries::exists_answered_turn(&self.db, request_id).await?
        {
            return Ok(());
        }

        self.inspect_run(check.workflow_id, check.run_id, None).await
    }

    pub async fn report_blocked(&self, blocked: &StepBlocked) -> Result {
        let Some(run_id) = blocked.run_id else {
            return Ok(());
        };

        let step = &blocked.step_id;
        let problem = match blocked.reason {
            Some(BlockReason::UndeclaredLabel) => {
                Problem::behavioural(format!("Step {step} returned an undeclared decision label."))
            }
            _ => Problem::operational(format!("Step {step} was blocked.")),
        };
        self.inspect_run(blocked.workflow_id, run_id, Some(problem)).await
    }

    pub async fn report_turn(&self, failed: &On<BotTurnFailed>) -> Result {
        let Some(source) = self.events.get(failed.turn.origin_event_id).await? else {
            return Ok(());
        };
        let reason = evidence::redacted(&failed.reason);

        if let Some(ready) = source.on::<StepReady>() {
            let failure = format!("Agent step {} failed. {reason}", ready.step_id);
            return self
                .inspect_run(ready.workflow_id, ready.run_id, Some(Problem::operational(failure)))
                .await;
        }

        if let Some(fired) = source.on::<ScheduleTriggered>() {
            let Some(workflow_id) = fired.subscription_ids.first().copied() else {
                return Ok(());
            };
            let failure = format!("The scheduled turn failed. {reason}");
            return self.inspect(workflow_id, Some(source), None, Some(Problem::operational(failure))).await;
        }

        let request = match failed.envelope().causation_id {
            Some(request_id) => self.events.get_as::<BotTurnRequested>(request_id).await?,
            None => None,
        };
        let Some(workflow_id) = request.and_then(|request| request.subscription_id) else {
            return Ok(());
        };
        let workflow = self.revisions.find(workflow_id).await?;
        if workflow.is_none_or(|workflow| workflow.graph.is_none()) {
            return Ok(());
        }

        let problem = Problem::operational("The workflow turn failed.");
        self.inspect(workflow_id, Some(source), None, Some(problem)).await
    }

    pub async fn report_action(&self, failed: &HookFailed) -> Result {
        let mut source = self.events.get(failed.event_id).await?;
        if let Some(event) = &source
            && let Some(cause_id) = event.envelope.causation_id
            && !event.is::<ActionRequested>()
        {
            source = self.events.get(cause_id).await?;
        }

        let Some(action) = source.and_then(|source| source.on::<ActionRequested>()) else {
            return Ok(());
        };
        let step = &action.step;
        let failure = format!("Step {} failed. Check for external effects before retrying.", step.step_id);
        self.inspect_run(step.workflow_id, step.run_id, Some(Problem::operational(failure))).await
    }

    async fn inspect_run(&self, workflow_id: Uuid, run_id: Uuid, problem: Option<Problem>) -> Result {
        match self.events.get(run_id).await? {
            Some(origin) => self.inspect(workflow_id, Some(origin), None, problem).await,
            None => Ok(()),
        }
    }

    async fn inspect(
        &self,
        workflow_id: Uuid,
        origin: Option<Occurrence>,
        at: Option<DateTime<Utc>>,
        problem: Option<Problem>,
    ) -> Result {
        let Some(run) = self.find_due(workflow_id, origin, at).await? else {
            return Ok(());
        };
        let problem = match problem {
            Some(problem) => Some(problem),
            None => self.find_unfinished(&run).await?,
        };

        let DueRun { workflow, user_id, .. } = &run;
        if !self.reviews.is_allowed(workflow.bot_id, *user_id, workflow.graph.as_ref()).await?
            || self.revisions.find_locked(workflow_id).await?.is_none()
        {
            return Ok(());
        }

        let last = self.reviews.find_review(workflow_id).await?;
        if let Some(problem) = problem {
            let observed = self.observe(&run).await?;
            return self.report_failure(&run, problem, observed, last.as_ref()).await;
        }

        let Some(origin) = &run.origin else {
            return Ok(());
        };
        let Some(review) = last.filter(is_settled) else {
            return self.record(&run, origin, 0, None).await;
        };

        let observed = self.observe(&run).await?;
        let comparison = match self.judge(&run, origin, &review, &observed).await? {
            Judgement::Failed(problem) => {
                return self.report_failure(&run, problem, observed, Some(&review)).await;
            }
            Judgement::Open(comparison) => Some(comparison),
            Judgement::Settled => None,
        };
        let priority = rank_audit(&run.workflow, origin, &review, &observed)?;
        self.record(&run, origin, priority, comparison).await
    }

    async fn record(
        &self,
        run: &DueRun,
        origin: &Occurrence,
        priority: u32,
        comparison: Option<EffectComparison>,
    ) -> Result {
        let DueRun { workflow, user_id, occurrence, .. } = run;
        let inspected = RunInspected {
            user_id: *user_id,
            bot_id: workflow.bot_id,
            workflow_id: workflow.id,
            family_id: workflow.family_id(),
            revision_id: workflow.revision_id(),
            run_id: origin.id(),
            occurrence: occurrence.clone(),
            title: workflow.title.clone(),
            priority,
            comparison,
        };
        let key = format!("{}:{}:{occurrence}", RunInspected::NAME, workflow.id);
        self.events.emit(inspected.keyed(key)).await?;
        Ok(())
    }

    async fn find_due(
        &self,
        workflow_id: Uuid,
        origin: Option<Occurrence>,
        at: Option<DateTime<Utc>>,
    ) -> Result<Option<DueRun>> {
        let workflow = self.revisions.find(workflow_id).await?;
        let Some(workflow) = workflow.filter(|workflow| !workflow.draft && !workflow.expired()) else {
            return Ok(None);
        };
        let Some(user_id) = workflow.user_id else {
            return Ok(None);
        };

        if workflow.event_type != origin.as_ref().map_or(ScheduleTriggered::NAME, |origin| origin.name()) {
            return Ok(None);
        }

        let fired = origin.as_ref().and_then(|origin| origin.on::<ScheduleTriggered>());
        let at = fired.filter(|fired| !fired.manual).map(|fired| fired.at).or(at);
        let occurrence = match (&at, &origin) {
            (Some(at), _) => iso_format(at),
            (None, Some(origin)) => origin.id().to_string(),
            (None, None) => return Ok(None),
        };

        Ok(Some(DueRun { workflow, user_id, occurrence, origin, at }))
    }

    async fn find_unfinished(&self, run: &DueRun) -> Result<Option<Problem>> {
        let Some(origin) = &run.origin else {
            return Ok(Some(Problem::operational("The scheduled trigger was not recorded.")));
        };

        if run.workflow.graph.is_none() {
            let completed = queries::exists_completed_turn(&self.db, origin.id(), run.workflow.id).await?;
            return Ok((!completed).then(|| Problem::operational("The scheduled turn did not complete.")));
        }

        let pending = self.runs.unfinished(&run.workflow, origin.id()).await?;
        Ok(pending.map(|step_id| {
            Problem::operational(format!(
                "Completion was not confirmed for step {step_id}. Check delivery before retrying."
            ))
        }))
    }

    async fn observe(&self, run: &DueRun) -> Result<RunEvidence> {
        match &run.origin {
            Some(origin) => Ok(evidence::collect(&self.runs.trace(&run.workflow, origin).await?)),
            None => Ok(RunEvidence::missing(&run.workflow.event_type)),
        }
    }

    async fn judge(
        &self,
        run: &DueRun,
        origin: &Occurrence,
        review: &On<dyn RecoveryEvent>,
        observed: &RunEvidence,
    ) -> Result<Judgement> {
        if origin.envelope.occurred_at <= review.occurred_at() {
            return Ok(Judgement::Settled);
        }

        let incident = review.incident();
        let case = match &run.workflow.graph {
            Some(graph) => evidence::matching_case(origin, incident, observed, graph)?,
            None => None,
        };

        if let Some(case) = case {
            match verification::compare(case, &observed.outputs, 0) {
                Comparison::Same => {}
                Comparison::Different => {
                    let failure = "Actual delivery differed from a frozen source case.";
                    return Ok(Judgement::Failed(Problem::behavioural(failure)));
                }
                Comparison::Open(comparison) => {
                    let accepted = incident
                        .accepted
                        .iter()
                        .any(|prior| prior.case == comparison.case && prior.actual == comparison.actual);

                    if !accepted {
                        return Ok(Judgement::Open(comparison));
                    }
                }
            }
        }

        self.reviews.confirm(review, case, observed.clone(), origin.id()).await?;
        Ok(Judgement::Settled)
    }

    async fn report_failure(
        &self,
        run: &DueRun,
        problem: Problem,
        observed: RunEvidence,
        last: Option<&On<dyn RecoveryEvent>>,
    ) -> Result {
        let reopened = last.filter(|last| {
            let source = last.occurrence();
            (source.is::<RepairApplied>() || source.is::<RepairDeferred>()) && self.policy.is_cooling(last)
        });
        let chain_id = reopened.map_or_else(Uuid::now_v7, |last| last.chain_id());
        let started_at = run.origin.as_ref().map(|origin| origin.envelope.occurred_at);

        let incident = Incident::about(&run.workflow, run.user_id, &run.occurrence, problem.failure)?;
        let failure = FailureDetected {
            incident: Incident {
                run_at: run.at.or(started_at),
                behavioural: problem.behavioural,
                evidence: Some(observed),
                ..incident
            },
        };
        let key = failure_key(&failure.incident);
        self.events.emit(failure.keyed(key).correlated(chain_id)).await?;
        Ok(())
    }
}

pub fn failure_key(incident: &Incident) -> String {
    format!("workflows.failure:{}:{}", incident.workflow_id, incident.occurrence)
}

fn rank_audit(
    workflow: &SavedWorkflow,
    origin: &Occurrence,
    review: &On<dyn RecoveryEvent>,
    observed: &RunEvidence,
) -> Result<u32> {
    let age = origin.envelope.occurred_at - review.occurred_at();
    let Some(graph) = workflow.graph.as_ref().filter(|graph| graph.decisions().next().is_some()) else {
        return Ok(0);
    };

    if origin.is::<ScheduleTriggered>()
        || age <= TimeDelta::zero()
        || evidence::matching_case(origin, review.incident(), observed, graph)?.is_some()
    {
        return Ok(0);
    }

    let source = review.occurrence();
    let repaired = source.is::<RepairApplied>() || source.is::<RepairVerified>();
    Ok(1 + u32::from(observed.outputs.is_empty()) + u32::from(repaired && age < RECENT_REPAIR))
}
