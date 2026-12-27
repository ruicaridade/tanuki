use chrono::TimeDelta;
use rust_decimal::Decimal;
use sha2::{Digest, Sha256};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::queries::bot as bots;
use tanuki::services::Models;
use tanuki_workflows::runs::WorkflowRuns;

use crate::answers::Answer;
use crate::errors::AnswerError;
use crate::events::{
    AuditCompleted, AuditOutcome, AuditRequested, Consultation, FailureDetected, Incident,
    MaintenanceChecked, RecoveryEvent, RepairApplied, RepairVerified, Review, RunHealthy, RunInspected,
    VerificationInconclusive, WorkflowActivated,
};
use crate::policy::MaintenancePolicy;
use crate::reviews::Reviews;
use crate::schema::{EffectComparison, MAX_FIELDS, RunEvidence, Scenario};
use crate::verification::{self, Comparison};
use crate::verifier::{read_answer, read_verdict};
use crate::watchdog::failure_key;
use crate::{acceptance, evidence, queries};

const AUDITABLE: [&str; 6] = [
    MaintenanceChecked::NAME,
    WorkflowActivated::NAME,
    RunHealthy::NAME,
    RepairApplied::NAME,
    RepairVerified::NAME,
    VerificationInconclusive::NAME,
];

#[derive(Service)]
pub struct Audits {
    db: Db,
    events: EventSink,
    policy: Dep<MaintenancePolicy>,
    reviews: Dep<Reviews>,
    runs: Dep<WorkflowRuns>,
    models: Dep<dyn Models>,
}

impl Audits {
    pub async fn sample(&self, run: &On<RunInspected>) -> Result {
        if !self.is_drawn(run) || !self.can_afford(run.bot_id).await? {
            return Ok(());
        }

        let review = self.reviews.find_review(run.workflow_id).await?;
        let Some(review) = review.filter(|review| is_auditable(review, run)) else {
            return Ok(());
        };
        let settled = review.incident();
        let workflow = self.reviews.find_maintained(settled).await?;
        let origin = self.events.get(run.run_id).await?;
        let bot = bots::find_bot_by_id(&self.db, run.bot_id).await?;
        let (Some(workflow), Some(origin), Some(bot)) = (workflow, origin, bot) else {
            return Ok(());
        };

        let observed = evidence::collect(&self.runs.trace(&workflow, &origin).await?);
        if !is_judgeable(settled, &observed, run) {
            return Ok(());
        }

        let models = self.models.catalog().await?;
        let model = models.find_for(&bot);
        let failure = "The observed result differed from the sampled expectation.";
        let incident = Incident {
            intent: settled.intent.clone(),
            expectations: settled.expectations.clone(),
            holdout: settled.holdout.clone(),
            evidence: Some(observed),
            behavioural: true,
            ..Incident::about(&workflow, run.user_id, &run.occurrence, failure)?
        };
        let audit = AuditRequested {
            review: Review::of(incident),
            consultation: Consultation {
                comparison: run.comparison.clone(),
                verifier_model_id: model.map(|model| self.policy.verifier(&model.model_id)),
                ..Consultation::about_occurrence()
            },
            review_id: review.id(),
            run_id: Some(run.run_id),
            audit_id: None,
            first_cost: None,
        };
        let key = format!("{}:{}:{}", AuditRequested::NAME, run.workflow_id, run.occurrence);

        if let Some(audit) = self.reviews.prepare(audit).await? {
            self.events.emit(audit.keyed(key).correlated(Uuid::now_v7())).await?;
        }

        Ok(())
    }

    pub async fn receive(&self, event: &On<dyn TurnEvent>) -> Result {
        let turn = event.turn();
        let source = self.events.get_as::<AuditRequested>(turn.origin_event_id).await?;
        let Some(audit) = source.filter(|audit| audit.review.incident.bot_id == turn.bot_id) else {
            return Ok(());
        };
        let Some(Answer { reply, cost }) = Answer::read(event) else {
            return Ok(());
        };
        let cost = match audit.audit_id {
            Some(_) => cost.zip(audit.first_cost).map(|(cost, first)| cost + first),
            None => cost,
        };

        let (Ok(text), Some(observed)) = (reply, &audit.review.incident.evidence) else {
            return self.complete(&audit, AuditOutcome::Inconclusive, cost).await;
        };
        if self.is_stale(&audit).await? {
            return self.complete(&audit, AuditOutcome::Stale, cost).await;
        }

        let affordable = cost.is_some() && self.can_afford(turn.bot_id).await?;
        match judge(&audit, &text, &observed.outputs) {
            Ok((case, Comparison::Same)) => {
                self.complete(&audit, AuditOutcome::Matched, cost).await?;
                self.confirm(&audit, &case, observed.clone()).await
            }
            Ok((case, Comparison::Different)) => {
                self.complete(&audit, AuditOutcome::Mismatch, cost).await?;
                let incident = Incident { regressions: vec![case], ..audit.review.incident.clone() };
                let key = failure_key(&incident);
                self.events.emit(FailureDetected { incident }.keyed(key)).await?;
                Ok(())
            }
            Ok((_, Comparison::Open(comparison))) if affordable => {
                self.judge_content(&audit, comparison, cost).await
            }
            Ok((_, Comparison::Open(_))) | Err(_) => {
                self.complete(&audit, AuditOutcome::Inconclusive, cost).await
            }
        }
    }

    fn is_drawn(&self, run: &On<RunInspected>) -> bool {
        if !self.policy.audits() {
            return false;
        }

        let digest = Sha256::digest(run.occurrence().dedupe_key());
        let draw = digest.iter().take(8).rev().fold(0.0, |rest, byte| (rest + f64::from(*byte)) / 256.0);
        run.comparison.is_some() || draw < self.policy.audit_rate * f64::from(run.priority)
    }

    async fn can_afford(&self, bot_id: Uuid) -> Result<bool> {
        let costs = queries::list_audit_costs(&self.db, bot_id, utc_now() - TimeDelta::days(1)).await?;
        let turns = costs.len();
        let spent = costs.into_iter().sum::<Option<Decimal>>();

        Ok(turns < self.policy.audit_daily_limit
            && spent.is_some_and(|spent| spent < self.policy.audit_daily_budget))
    }

    async fn is_stale(&self, audit: &AuditRequested) -> Result<bool> {
        Ok(!self.reviews.is_active(audit.review_id, &audit.review.incident).await?)
    }

    async fn complete(
        &self,
        audit: &On<AuditRequested>,
        outcome: AuditOutcome,
        cost: Option<Decimal>,
    ) -> Result {
        let audit_id = audit.audit_id.unwrap_or(audit.id());
        let mut completed =
            AuditCompleted { outcome, cost }.keyed(format!("{}:{audit_id}", AuditCompleted::NAME));
        completed.envelope.causation_id = Some(audit_id);
        self.events.emit(completed).await?;
        Ok(())
    }

    async fn judge_content(
        &self,
        audit: &On<AuditRequested>,
        comparison: EffectComparison,
        cost: Option<Decimal>,
    ) -> Result {
        let content = AuditRequested {
            review: Review::of(audit.review.incident.clone()),
            consultation: Consultation {
                comparison: Some(comparison),
                verifier_model_id: audit.consultation.verifier_model_id.clone(),
                ..Consultation::about_occurrence()
            },
            review_id: audit.review_id,
            run_id: audit.run_id,
            audit_id: Some(audit.id()),
            first_cost: cost,
        };

        if let Some(content) = self.reviews.prepare(content).await? {
            let key = format!("{}:content:{}", AuditRequested::NAME, audit.id());
            self.events.emit(content.keyed(key)).await?;
        }

        Ok(())
    }

    async fn confirm(&self, audit: &AuditRequested, case: &Scenario, observed: RunEvidence) -> Result {
        let compared = audit.consultation.comparison.is_some() && audit.audit_id.is_none();
        let Some(run_id) = audit.run_id.filter(|_| compared) else {
            return Ok(());
        };

        match self.reviews.find_review(audit.review.incident.workflow_id).await? {
            Some(review) => self.reviews.confirm(&review, Some(case), observed, run_id).await,
            None => Ok(()),
        }
    }
}

fn is_auditable(review: &On<dyn RecoveryEvent>, run: &RunInspected) -> bool {
    let incident = review.incident();
    let source = review.occurrence();
    let undecided = source.is::<VerificationInconclusive>() && !incident.initial;

    if !AUDITABLE.contains(&source.name()) || incident.revision_id != run.revision_id || undecided {
        return false;
    }

    let judged = incident.original.as_ref().is_some_and(|graph| {
        let isolated = graph.agents().all(|agent| !agent.examples.is_empty());
        !graph.runs_code() && (run.comparison.is_some() || isolated)
    });

    judged
        && !incident.intent.is_empty()
        && incident.plan.is_some()
        && incident.expectations.is_some()
        && incident.holdout.is_some()
        && incident.frozen_cases().all(|case| case.observation.is_none())
}

fn is_judgeable(incident: &Incident, observed: &RunEvidence, run: &RunInspected) -> bool {
    let expected = incident.expectations.as_ref();

    evidence::confirms(observed)
        && expected.is_some_and(|expected| observed.trigger == expected.source.event_type.as_str())
        && (!observed.fields.is_empty() || run.comparison.is_some())
        && observed.fields.len() <= MAX_FIELDS
        && !observed.outputs.iter().any(|output| output == evidence::REDACTED)
}

fn judge(
    audit: &AuditRequested,
    text: &str,
    actual: &[String],
) -> Result<(Scenario, Comparison), AnswerError> {
    if let Some(comparison) = &audit.consultation.comparison {
        let verdict = if read_verdict(text)? { Comparison::Same } else { Comparison::Different };
        return Ok((comparison.case.clone(), verdict));
    }

    let case = acceptance::regression(&audit.review.incident, read_answer(text)?)?;
    let verdict = verification::compare(&case, actual, 0);
    Ok((case, verdict))
}
