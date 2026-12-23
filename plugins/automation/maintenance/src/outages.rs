use std::collections::BTreeSet;

use chrono::{DateTime, TimeDelta, Utc};
use tanuki::clock::utc_now;
use tanuki::event::Draft;
use tanuki::prelude::*;
use tanuki::schema::workflow::StepId;
use tanuki_schedules::events::ScheduleTriggered;
use tanuki_workflows::events::NotificationDelivered;
use tanuki_workflows::revisions::WorkflowRevisions;
use tanuki_workflows::runs::WorkflowRuns;

use crate::events::{FailureDetected, Incident, OutageCheckRequested, OutageUpdated, RunInspected};
use crate::notices::attention_needed;
use crate::reviews::Reviews;
use crate::{evidence, queries, timers};

const WINDOW: TimeDelta = TimeDelta::hours(24);
const REPEATED_FAILURES: usize = 3;

#[derive(Service)]
pub struct Outages {
    db: Db,
    events: EventSink,
    reviews: Dep<Reviews>,
    revisions: Dep<WorkflowRevisions>,
    runs: Dep<WorkflowRuns>,
}

impl Outages {
    pub async fn find_latest(&self, revision_id: Uuid) -> Result<Option<On<OutageUpdated>>> {
        match queries::find_outage(&self.db, revision_id).await? {
            Some(event_id) => self.events.get_as(event_id).await,
            None => Ok(None),
        }
    }

    pub async fn record(&self, failure: &On<FailureDetected>) -> Result {
        let incident = &failure.incident;
        let Some(workflow) = self.reviews.find_current(incident).await? else {
            return Ok(());
        };

        let revision_id = incident.revision_id.unwrap_or(incident.workflow_id);
        let prior = self.find_latest(revision_id).await?;
        let failed_at = incident.run_at.unwrap_or(failure.occurred_at());

        if prior.as_ref().is_some_and(|prior| prior.failed_runs == 0 && failed_at <= prior.through) {
            return Ok(());
        }

        let now = utc_now();
        let failed_runs = prior.as_ref().map_or(0, |prior| prior.failed_runs) + 1;
        let earlier = prior.iter().flat_map(|prior| &prior.recent).copied();
        let recent: Vec<_> = earlier.filter(|at| *at > now - WINDOW).chain([failed_at]).collect();
        let first_failure = prior.as_ref().and_then(|prior| prior.first_failure).unwrap_or(failure.id());

        let consecutive = failed_runs as usize >= REPEATED_FAILURES;
        let repeated = recent.len() >= REPEATED_FAILURES;
        let informed = prior.as_ref().is_some_and(|prior| prior.notified);
        let notified = informed || consecutive || repeated || !timers::runs_again(&workflow, now)?;

        if !notified && first_failure == failure.id() {
            let check = OutageCheckRequested {
                workflow_id: incident.workflow_id,
                revision_id: incident.revision_id,
                first_failure,
            };
            let delay = (failed_at + WINDOW - now).to_std().unwrap_or_default();
            self.events.emit_after(delay, check).await?;
        }

        let outage = OutageUpdated {
            incident: incident.clone(),
            first_failure: Some(first_failure),
            recent: if notified { Vec::new() } else { recent },
            failed_runs,
            failed_steps: list_affected(incident, prior.as_ref()),
            through: prior.map_or(failed_at, |prior| prior.through.max(failed_at)),
            notified,
        };
        self.events.emit(outage.draft().correlated(revision_id)).await?;

        if notified && !informed {
            let summary = match failed_runs {
                _ if repeated && !consecutive => "Three runs failed in the last 24 hours.".to_owned(),
                1 => "1 failed run.".to_owned(),
                _ => format!("{failed_runs} failed runs."),
            };
            self.events.emit(warn(incident, &summary)).await?;
        }

        Ok(())
    }

    pub async fn escalate(&self, check: &OutageCheckRequested) -> Result {
        let workflow = self.revisions.find_locked(check.workflow_id).await?;
        if workflow.is_none_or(|workflow| workflow.revision_id() != check.revision_id) {
            return Ok(());
        }

        let prior = self.find_latest(check.revision_id.unwrap_or(check.workflow_id)).await?;
        let open = |outage: &On<OutageUpdated>| {
            outage.first_failure == Some(check.first_failure) && !outage.notified && outage.failed_runs > 0
        };
        let Some(outage) = prior.filter(open) else {
            return Ok(());
        };
        if self.reviews.find_current(&outage.incident).await?.is_none() {
            return Ok(());
        }

        let notified = OutageUpdated { recent: Vec::new(), notified: true, ..OutageUpdated::clone(&outage) };
        self.events.emit(notified.draft().correlated(outage.chain_id())).await?;

        let mut warning = warn(&outage.incident, "No recovery was confirmed within 24 hours.");
        warning.envelope.causation_id = Some(check.first_failure);
        self.events.emit(warning).await?;
        Ok(())
    }

    pub async fn resolve(&self, run: &RunInspected) -> Result {
        if self.revisions.find_locked(run.workflow_id).await?.is_none() {
            return Ok(());
        }

        let revision_id = run.revision_id.unwrap_or(run.workflow_id);
        let prior = self.find_latest(revision_id).await?.filter(|outage| outage.failed_runs > 0);
        let (Some(outage), Some(origin)) = (prior, self.events.get(run.run_id).await?) else {
            return Ok(());
        };

        let at = expected_at(&origin);
        if at <= outage.through {
            return Ok(());
        }

        let confirmed = self.runs.confirmed(run.workflow_id, run.run_id, &outage.failed_steps).await?;
        let mut pending = outage.failed_steps.clone();
        pending.retain(|step_id| !confirmed.contains(step_id));

        if !pending.is_empty() && confirmed.is_empty() {
            return Ok(());
        }

        let open = !pending.is_empty();
        let update = OutageUpdated {
            incident: outage.incident.clone(),
            first_failure: outage.first_failure.filter(|_| open),
            recent: outage.recent.clone(),
            failed_runs: if open { outage.failed_runs } else { 0 },
            failed_steps: pending,
            through: at,
            notified: open && outage.notified,
        };
        self.events.emit(update.draft().correlated(revision_id)).await?;
        Ok(())
    }
}

pub fn expected_at(origin: &Occurrence) -> DateTime<Utc> {
    let fired = origin.on::<ScheduleTriggered>().filter(|fired| !fired.manual);
    fired.map_or(origin.envelope.occurred_at, |fired| fired.at)
}

fn warn(incident: &Incident, summary: &str) -> Draft<NotificationDelivered> {
    let advice = if incident.behavioural {
        "Review the decision instructions and expected outputs."
    } else {
        "Check service and delivery receipts. No action was replayed."
    };
    attention_needed(incident, &format!("{summary} {advice}"), true)
}

fn list_affected(incident: &Incident, prior: Option<&On<OutageUpdated>>) -> Vec<StepId> {
    let mut affected: BTreeSet<StepId> =
        prior.iter().flat_map(|prior| &prior.failed_steps).cloned().collect();

    if let (Some(graph), Some(observed)) = (&incident.original, &incident.evidence) {
        let blocked = evidence::blocked_steps(observed);
        let steps = graph.steps().iter().filter(|step| step.connection().is_some()).map(|step| step.id());

        if blocked.is_empty() {
            affected.extend(steps.filter(|id| !observed.steps.contains_key(id.as_str())).take(1).cloned());
        } else {
            affected.extend(steps.filter(|id| blocked.contains(&id.as_str())).cloned());
        }
    }

    affected.into_iter().collect()
}
