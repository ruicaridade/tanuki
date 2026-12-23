use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::queries::{bot as bots, user as users};
use tanuki::schema::parse;
use tanuki::schema::workflow::RUN_GRACE;
use tanuki::services::Access;
use tanuki_workflows::errors::WorkflowError;
use tanuki_workflows::publisher::WorkflowPublisher;
use tanuki_workflows::revisions::WorkflowRevisions;

use crate::answers::Answer;
use crate::events::{
    ApprovalRequired, FailureDetected, Incident, MaintenanceChecked, RecoveryEvent, RepairApplied,
    RepairApproved, RepairDeferred, RepairExhausted, RepairProposed, RepairRequested, Review, ReviewStep,
    SimulationCompleted, VerificationInconclusive, WorkflowActivated, is_settled,
};
use crate::evidence::clip;
use crate::notices::attention_needed;
use crate::outages::Outages;
use crate::policy::MaintenancePolicy;
use crate::proposals::revise;
use crate::reviews::Reviews;
use crate::schema::RepairProposal;
use crate::verifier::Verifier;
use crate::{queries, timers};

#[derive(Service)]
pub struct Repairs {
    db: Db,
    events: EventSink,
    access: Dep<dyn Access>,
    policy: Dep<MaintenancePolicy>,
    reviews: Dep<Reviews>,
    verifier: Dep<Verifier>,
    outages: Dep<Outages>,
    publisher: Dep<WorkflowPublisher>,
    revisions: Dep<WorkflowRevisions>,
}

impl Repairs {
    pub async fn begin(&self, failure: &On<FailureDetected>) -> Result {
        let mut incident = failure.incident.clone();
        if !incident.behavioural || self.reviews.find_maintained(&incident).await?.is_none() {
            return self.outages.record(failure).await;
        }

        let previous = self.reviews.find_review(incident.workflow_id).await?;
        if let Some(previous) =
            previous.filter(|previous| previous.incident().revision_id == incident.revision_id)
        {
            if !self.reopens(&previous) {
                return Ok(());
            }

            incident = self.carry_over(&previous, incident);
        }

        self.verifier.reproduce(incident).await
    }

    pub async fn receive(&self, step: ReviewStep, answer: Answer) -> Result {
        match step {
            ReviewStep::Repair(request) => {
                self.propose(request.review.incident, &answer.reply.unwrap_or_default()).await
            }
            ReviewStep::Expectations(request) => {
                self.verifier.receive_expectations(*request, &answer.reply.unwrap_or_default()).await
            }
            ReviewStep::Scenario(request) => self.verifier.receive_scenario(*request, answer.reply).await,
            ReviewStep::Probe(request) => self.verifier.receive_probe(*request, answer.reply).await,
        }
    }

    pub async fn expire(&self, step: ReviewStep) -> Result {
        let review = match step {
            ReviewStep::Expectations(request) => {
                return self.verifier.retry(*request, "Verifier timed out.").await;
            }
            ReviewStep::Scenario(request) => request.review,
            ReviewStep::Probe(request) => request.review,
            ReviewStep::Repair(request) => request.review,
        };
        self.request(review.incident, "Review turn timed out.").await
    }

    pub async fn consider(&self, proposed: &On<RepairProposed>) -> Result {
        let mut incident = proposed.incident.clone();
        if !self.reviews.is_active(proposed.id(), &incident).await? {
            return Ok(());
        }

        if let Some(proposal) = &proposed.proposal {
            incident = incident.noting(clip(&proposal.reason, 600));

            if let Some(candidate) = revise(&incident, proposal) {
                return self.verifier.simulate(candidate, 0).await;
            }

            if self.can_defer(&incident, proposal).await? {
                let deferred = Incident { candidate: incident.original.clone(), ..incident };
                return self.reviews.advance(RepairDeferred { incident: deferred }.draft()).await;
            }
        }

        let error = "Provide a revised plan preserving examples, or explain the blocker.";
        self.request(incident, error).await
    }

    pub async fn conclude(&self, simulation: &On<SimulationCompleted>) -> Result {
        let mut incident = simulation.incident.clone();
        if !self.reviews.is_active(simulation.id(), &incident).await? {
            return Ok(());
        }

        let changed = incident.changed();
        if let Some(error) = &simulation.error {
            if !changed {
                incident.baseline_failure = Some(error.clone());
            }

            return self.request(incident, error).await;
        }

        if !incident.initial && !changed {
            let reason = "The failure did not recur in isolation. Review the live run.".to_owned();
            return self.reviews.advance(VerificationInconclusive { incident, reason }.draft()).await;
        }

        if changed && incident.baseline_failure.is_none() {
            return self.reviews.advance(VerificationInconclusive::new(incident).draft()).await;
        }

        if self.corrects_unverified_edit(&incident).await? {
            incident.approval = Some("Review the proposed correction to your unverified edit.".to_owned());
        }

        if incident.approval.is_some() {
            return self.reviews.advance(ApprovalRequired { incident }.draft()).await;
        }

        self.apply(incident).await
    }

    pub async fn approve(&self, user: &User, workflow_id: Uuid, approval_id: Uuid) -> Result {
        self.revisions.find_locked(workflow_id).await?;
        let review = self.reviews.find_review(workflow_id).await?.filter(|review| {
            review.occurrence().is::<ApprovalRequired>()
                && review.id() == approval_id
                && review.incident().user_id == user.id
                && review.incident().workflow_id == workflow_id
        });
        let review = review.ok_or_else(|| WorkflowError::because("This review is no longer available."))?;

        let incident = review.incident().clone();
        let bot = bots::find_bot_by_id(&self.db, incident.bot_id).await?;
        let bot = bot.ok_or_else(WorkflowError::invalid)?;
        self.access.require(&bot, Some(user.id), BotAccessLevel::Edit).await?;

        self.reviews.advance(RepairApproved { incident }.caused_by(review.envelope())).await
    }

    pub async fn apply_approved(&self, approved: &On<RepairApproved>) -> Result {
        if !self.reviews.is_active(approved.id(), &approved.incident).await? {
            return Ok(());
        }

        self.apply(approved.incident.clone()).await
    }

    pub async fn report(&self, review: &On<dyn RecoveryEvent>) -> Result {
        let incident = review.incident();
        if self.reviews.find_maintained(incident).await?.is_none() {
            return Ok(());
        }

        let source = review.occurrence();
        let reason = if source.is::<ApprovalRequired>() {
            if !self.reviews.is_active(review.id(), incident).await? {
                return Ok(());
            }

            let approval = incident.approval.as_deref().unwrap_or_default();
            format!("Review the proposed change in the workflow editor. {approval}")
        } else if let Some(inconclusive) = source.on::<VerificationInconclusive>() {
            inconclusive.reason.clone()
        } else {
            let limit = if self.policy.is_spent(incident) { "budget" } else { "limit" };
            let unit = if incident.attempt == 1 { "attempt" } else { "attempts" };
            format!("Repair {limit} reached after {} {unit}.", incident.attempt)
        };

        self.events.emit(attention_needed(incident, &reason, false)).await?;
        Ok(())
    }

    async fn request(&self, incident: Incident, error: &str) -> Result {
        let incident = incident.noting(clip(error, 1500));
        if self.policy.is_exhausted(&incident) {
            return self.reviews.advance(RepairExhausted { incident }.draft()).await;
        }

        let attempt = incident.attempt + 1;
        let incident = Incident { attempt, observed: Vec::new(), ..incident };
        self.reviews.ask(RepairRequested { review: Review::of(incident) }).await
    }

    async fn propose(&self, incident: Incident, text: &str) -> Result {
        let proposed = match read_proposal(text) {
            Ok(proposal) => RepairProposed { incident, proposal: Some(proposal) },
            Err(error) => {
                RepairProposed { incident: incident.noting(clip(&error.to_string(), 1200)), proposal: None }
            }
        };
        self.reviews.advance(proposed.draft()).await
    }

    fn reopens(&self, previous: &On<dyn RecoveryEvent>) -> bool {
        let source = previous.occurrence();

        if source.is::<ApprovalRequired>() {
            return false;
        }
        if source.is::<VerificationInconclusive>() {
            return previous.incident().initial;
        }
        if source.is::<RepairExhausted>() {
            return !self.policy.is_cooling(previous);
        }

        is_settled(previous) || utc_now() - previous.occurred_at() >= RUN_GRACE
    }

    fn carry_over(&self, previous: &On<dyn RecoveryEvent>, mut incident: Incident) -> Incident {
        let source = previous.occurrence();
        let before = previous.incident().clone();
        let repaired = source.is::<RepairApplied>() || source.is::<RepairDeferred>();

        if repaired && self.policy.is_cooling(previous) {
            incident.attempt = before.attempt;
            incident.history = before.history;
            incident.cost = before.cost;
        }

        incident.regressions.extend(before.regressions);
        Incident { expectations: before.expectations, holdout: before.holdout, ..incident }
    }

    async fn can_defer(&self, incident: &Incident, proposal: &RepairProposal) -> Result<bool> {
        if !proposal.await_next_run || proposal.instruction.is_some() || incident.draft {
            return Ok(false);
        }

        match self.revisions.find(incident.workflow_id).await? {
            Some(workflow) => timers::recurs(&workflow),
            None => Ok(false),
        }
    }

    async fn corrects_unverified_edit(&self, incident: &Incident) -> Result<bool> {
        match incident.revision_id {
            Some(revision_id) if incident.approval.is_none() && !incident.draft && incident.changed() => {
                Ok(!queries::exists_verified_revision(&self.db, revision_id).await?)
            }
            _ => Ok(false),
        }
    }

    async fn apply(&self, incident: Incident) -> Result {
        let bot = bots::find_bot_by_id(&self.db, incident.bot_id).await?;
        let user = users::find_user(&self.db, incident.user_id).await?;
        let (Some(bot), Some(user), Some(plan), Some(revision_id)) =
            (bot, user, incident.plan.clone(), incident.revision_id)
        else {
            return Ok(());
        };

        if !incident.draft && !incident.changed() {
            return self.reviews.advance(MaintenanceChecked { incident }.draft()).await;
        }

        let replaced = incident.workflow_id;
        let revising = self.publisher.revise(&bot, &user, replaced, revision_id, plan);
        let saved = match self.db.nested(revising).await {
            Ok(saved) => saved,
            Err(error) if error.internal() => return Err(error),
            Err(_) => {
                let error = "Activation refused. Recheck access and configuration.";
                return self.request(incident, error).await;
            }
        };

        let repaired = incident.baseline_failure.is_some() && incident.changed();
        let incident = Incident {
            draft: false,
            workflow_id: saved.subscription.id,
            original: incident.candidate.clone(),
            revision_id: saved.revision_id,
            ..incident
        };

        if repaired {
            self.reviews.replace(replaced, RepairApplied { incident }.draft()).await
        } else {
            self.reviews.replace(replaced, WorkflowActivated { incident }.draft()).await
        }
    }
}

fn read_proposal(text: &str) -> Result<RepairProposal> {
    let text = text.trim();
    let text = text.strip_prefix("```json").unwrap_or(text);
    let text = text.strip_suffix("```").unwrap_or(text);
    parse(serde_json::from_str(text)?)
}
