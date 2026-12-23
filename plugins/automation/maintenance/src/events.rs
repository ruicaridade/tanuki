use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use tanuki::memory::private_memory_actor;
use tanuki::prelude::*;
use tanuki::schema::workflow::StepId;
use tanuki_workflows::revisions::SavedWorkflow;
use tanuki_workflows::schema::{Automation, WorkflowGraph};

use crate::schema::{EffectComparison, Expectations, RepairProposal, RunEvidence, Scenario};

const UNFINISHED: &str = "Verification could not finish. Review the workflow and its checks.";

#[event("schedules.check.requested", starts_workflows = false)]
pub struct ScheduleCheckRequested {
    pub subscription_id: Uuid,
    pub at: DateTime<Utc>,
}

#[event("workflows.check.requested", starts_workflows = false)]
pub struct RunCheckRequested {
    pub workflow_id: Uuid,
    pub run_id: Uuid,
    #[serde(default)]
    pub request_id: Option<Uuid>,
}

#[event("workflows.run.inspected", is(PersonalEvent, BotEvent), starts_workflows = false)]
pub struct RunInspected {
    pub user_id: Uuid,
    pub bot_id: Uuid,
    pub workflow_id: Uuid,
    pub family_id: Uuid,
    pub revision_id: Option<Uuid>,
    pub run_id: Uuid,
    pub occurrence: String,
    pub title: String,
    #[serde(default)]
    pub priority: u32,
    #[serde(default)]
    pub comparison: Option<EffectComparison>,
}

#[schema]
pub enum AuditOutcome {
    Matched,
    Mismatch,
    Inconclusive,
    Stale,
}

#[event("workflows.audit.completed", starts_workflows = false)]
pub struct AuditCompleted {
    pub outcome: AuditOutcome,
    pub cost: Option<Decimal>,
}

#[schema]
pub struct Incident {
    pub workflow_id: Uuid,
    pub bot_id: Uuid,
    pub user_id: Uuid,
    pub occurrence: String,
    pub title: String,
    pub failure: String,
    #[serde(default)]
    pub run_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub attempt: u32,
    #[serde(default)]
    pub cost: Decimal,
    #[serde(default)]
    pub history: Vec<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub original: Option<WorkflowGraph>,
    #[serde(default)]
    pub candidate: Option<WorkflowGraph>,
    #[serde(default)]
    pub intent: String,
    #[serde(default)]
    pub revision_id: Option<Uuid>,
    #[serde(default)]
    pub family_id: Option<Uuid>,
    #[serde(default)]
    pub base: Option<Automation>,
    #[serde(default)]
    pub plan: Option<Automation>,
    #[serde(default)]
    pub expectations: Option<Expectations>,
    #[serde(default)]
    pub holdout: Option<Expectations>,
    #[serde(default)]
    pub evidence: Option<RunEvidence>,
    #[serde(default)]
    pub behavioural: bool,
    #[serde(default)]
    pub regressions: Vec<Scenario>,
    #[serde(default)]
    pub baseline_failure: Option<String>,
    #[serde(default)]
    pub approval: Option<String>,
    #[serde(default)]
    pub observed: Vec<String>,
    #[serde(default)]
    pub accepted: Vec<EffectComparison>,
    #[serde(default)]
    pub initial: bool,
}

impl Incident {
    pub fn about(
        workflow: &SavedWorkflow,
        user_id: Uuid,
        occurrence: impl Into<String>,
        failure: impl Into<String>,
    ) -> Result<Self> {
        let revision = workflow.revision.as_ref();
        let plan = revision.map(|revision| revision.automation()).transpose()?;

        Ok(Self {
            workflow_id: workflow.id,
            bot_id: workflow.bot_id,
            user_id,
            occurrence: occurrence.into(),
            title: workflow.title.clone(),
            failure: failure.into(),
            run_at: None,
            attempt: 0,
            cost: Decimal::ZERO,
            history: Vec::new(),
            draft: workflow.draft,
            original: workflow.graph.clone(),
            candidate: workflow.graph.clone(),
            intent: revision.map(|revision| revision.goal()).unwrap_or_default(),
            revision_id: workflow.revision_id(),
            family_id: Some(workflow.family_id()),
            base: plan.clone(),
            plan,
            expectations: None,
            holdout: None,
            evidence: None,
            behavioural: false,
            regressions: Vec::new(),
            baseline_failure: None,
            approval: None,
            observed: Vec::new(),
            accepted: Vec::new(),
            initial: false,
        })
    }

    pub fn changed(&self) -> bool {
        self.plan != self.base
    }

    pub fn independent_cases(&self) -> &[Scenario] {
        self.holdout.as_ref().map_or(&[], |holdout| &holdout.cases)
    }

    pub fn frozen_cases(&self) -> impl Iterator<Item = &Scenario> {
        let expected = self.expectations.iter().flat_map(|expected| &expected.cases);
        expected.chain(self.independent_cases())
    }

    pub fn known_cases(&self) -> impl Iterator<Item = &Scenario> {
        self.regressions.iter().chain(self.frozen_cases())
    }

    pub fn noting(mut self, note: impl Into<String>) -> Self {
        self.history.push(note.into());
        self
    }
}

pub trait RecoveryEvent: Send + Sync {
    fn incident(&self) -> &Incident;
}

pub trait ReviewTurn: RecoveryEvent + Conversational {
    fn review(&self) -> &Review;
}

#[schema]
pub struct Review {
    pub id: Uuid,
    #[serde(default)]
    pub route: String,
    pub incident: Incident,
}

impl Review {
    pub fn of(incident: Incident) -> Self {
        let route = format!("{}:{}", incident.bot_id, incident.user_id);
        Self { id: Uuid::now_v7(), route, incident }
    }
}

macro_rules! recovery_events {
    ($($event:ty),+ $(,)?) => {
        $(
            impl RecoveryEvent for $event {
                fn incident(&self) -> &Incident {
                    &self.incident
                }
            }
        )+
    };
}

macro_rules! review_turns {
    ($($event:ty => $conversation:literal),+ $(,)?) => {
        $(
            impl RecoveryEvent for $event {
                fn incident(&self) -> &Incident {
                    &self.review.incident
                }
            }

            impl ReviewTurn for $event {
                fn review(&self) -> &Review {
                    &self.review
                }
            }

            impl Conversational for $event {
                fn conversation_key(&self) -> String {
                    format!("{}{}", $conversation, self.review.id)
                }

                fn actor_id(&self) -> String {
                    self.conversation_key()
                }

                fn memory_actor_id(&self) -> String {
                    private_memory_actor(&[&self.conversation_key()])
                }
            }
        )+
    };
}

recovery_events!(
    OutageUpdated,
    FailureDetected,
    VerificationRequested,
    RepairProposed,
    SimulationCompleted,
    VerificationInconclusive,
    MaintenanceChecked,
    WorkflowActivated,
    RunHealthy,
    ApprovalRequired,
    RepairApproved,
    RepairApplied,
    RepairDeferred,
    RepairVerified,
    RepairExhausted,
);

review_turns!(
    ExpectationsRequested => "review:",
    ScenarioRequested => "review:",
    ProbeRequested => "review:",
    RepairRequested => "review:",
    AuditRequested => "audit:",
);

#[event("workflows.outage.updated", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct OutageUpdated {
    pub incident: Incident,
    #[serde(default)]
    pub first_failure: Option<Uuid>,
    #[serde(default)]
    pub recent: Vec<DateTime<Utc>>,
    pub failed_runs: u32,
    pub failed_steps: Vec<StepId>,
    pub through: DateTime<Utc>,
    pub notified: bool,
}

#[event("workflows.failure.detected", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct FailureDetected {
    pub incident: Incident,
}

#[event("workflows.verification.requested", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct VerificationRequested {
    pub incident: Incident,
    #[serde(default)]
    pub authoring_conversation: Option<String>,
}

#[schema]
#[derive(Default)]
pub struct Consultation {
    #[serde(default)]
    pub catalogue: String,
    #[serde(default)]
    pub comparison: Option<EffectComparison>,
    #[serde(default)]
    pub occurrence_only: bool,
    #[serde(default)]
    pub feedback: Option<String>,
    #[serde(default)]
    pub tool_names: Vec<String>,
    #[serde(default)]
    pub event_fields: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub verifier_model_id: Option<String>,
    #[serde(default)]
    pub fallback_model_id: Option<String>,
}

pub enum Question<'a> {
    Cases,
    Occurrence,
    Content(&'a EffectComparison),
}

impl Consultation {
    pub fn about_occurrence() -> Self {
        Self { occurrence_only: true, ..Self::default() }
    }

    pub fn about_content(comparison: EffectComparison) -> Self {
        Self { comparison: Some(comparison), ..Self::default() }
    }

    pub fn question(&self) -> Question<'_> {
        match &self.comparison {
            Some(comparison) => Question::Content(comparison),
            None if self.occurrence_only => Question::Occurrence,
            None => Question::Cases,
        }
    }

    pub fn retried(self, feedback: String) -> Self {
        let Self { verifier_model_id, fallback_model_id, .. } = self;
        let (verifier_model_id, fallback_model_id) = match self.feedback {
            Some(_) => (fallback_model_id, None),
            None => (verifier_model_id, fallback_model_id),
        };

        Self { feedback: Some(feedback), verifier_model_id, fallback_model_id, ..self }
    }
}

#[event(
    "workflows.expectations.requested",
    is(RecoveryEvent, ReviewTurn, Conversational),
    activity,
    background,
    counts_as_hop = false
)]
pub struct ExpectationsRequested {
    #[serde(flatten)]
    pub review: Review,
    #[serde(flatten)]
    pub consultation: Consultation,
}

#[event(
    "workflows.audit.requested",
    is(RecoveryEvent, ReviewTurn, Conversational),
    activity,
    background,
    counts_as_hop = false
)]
pub struct AuditRequested {
    #[serde(flatten)]
    pub review: Review,
    #[serde(flatten)]
    pub consultation: Consultation,
    pub review_id: Uuid,
    #[serde(default)]
    pub run_id: Option<Uuid>,
    #[serde(default)]
    pub audit_id: Option<Uuid>,
    #[serde(default)]
    pub first_cost: Option<Decimal>,
}

#[event(
    "workflows.scenario.requested",
    is(RecoveryEvent, ReviewTurn, Conversational),
    activity,
    background,
    counts_as_hop = false
)]
pub struct ScenarioRequested {
    #[serde(flatten)]
    pub review: Review,
    pub index: usize,
    pub instruction: String,
    pub sample: String,
}

#[event(
    "workflows.repair.requested",
    is(RecoveryEvent, ReviewTurn, Conversational),
    activity,
    background,
    counts_as_hop = false
)]
pub struct RepairRequested {
    #[serde(flatten)]
    pub review: Review,
}

#[event(
    "workflows.probe.requested",
    is(RecoveryEvent, ReviewTurn, Conversational),
    activity,
    background,
    counts_as_hop = false
)]
pub struct ProbeRequested {
    #[serde(flatten)]
    pub review: Review,
    pub index: usize,
}

#[event("workflows.repair.proposed", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct RepairProposed {
    pub incident: Incident,
    pub proposal: Option<RepairProposal>,
}

#[event("workflows.simulation.completed", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct SimulationCompleted {
    pub incident: Incident,
    #[serde(default)]
    pub error: Option<String>,
}

#[event("workflows.verification.inconclusive", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct VerificationInconclusive {
    pub incident: Incident,
    #[serde(default = "unfinished")]
    pub reason: String,
}

fn unfinished() -> String {
    UNFINISHED.to_owned()
}

impl VerificationInconclusive {
    pub fn new(incident: Incident) -> Self {
        Self { incident, reason: unfinished() }
    }
}

#[event("workflows.maintenance.checked", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct MaintenanceChecked {
    pub incident: Incident,
}

#[event("workflows.activation.completed", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct WorkflowActivated {
    pub incident: Incident,
}

#[event("workflows.run.completed", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct RunHealthy {
    pub incident: Incident,
    pub run_id: Uuid,
}

#[event("workflows.approval.requested", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct ApprovalRequired {
    pub incident: Incident,
}

#[event("workflows.repair.approved", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct RepairApproved {
    pub incident: Incident,
}

#[event("workflows.repair.applied", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct RepairApplied {
    pub incident: Incident,
}

#[event("workflows.repair.deferred", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct RepairDeferred {
    pub incident: Incident,
}

#[event("workflows.repair.verified", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct RepairVerified {
    pub incident: Incident,
    #[serde(default)]
    pub confirmation: Option<RunEvidence>,
    pub run_id: Uuid,
}

#[event("workflows.repair.exhausted", is(RecoveryEvent), activity, starts_workflows = false)]
pub struct RepairExhausted {
    pub incident: Incident,
}

#[event("workflows.outage.requested", starts_workflows = false)]
pub struct OutageCheckRequested {
    pub workflow_id: Uuid,
    pub revision_id: Option<Uuid>,
    pub first_failure: Uuid,
}

#[event("workflows.review.expired", starts_workflows = false)]
pub struct ReviewExpired {
    pub workflow_id: Uuid,
    pub review_id: Uuid,
}

const SETTLED: [&str; 8] = [
    MaintenanceChecked::NAME,
    WorkflowActivated::NAME,
    RepairApplied::NAME,
    RepairDeferred::NAME,
    RepairExhausted::NAME,
    RepairVerified::NAME,
    RunHealthy::NAME,
    VerificationInconclusive::NAME,
];

pub fn is_settled(review: &On<dyn RecoveryEvent>) -> bool {
    SETTLED.contains(&review.occurrence().name())
}

pub enum ReviewStep {
    Expectations(Box<ExpectationsRequested>),
    Scenario(Box<ScenarioRequested>),
    Probe(Box<ProbeRequested>),
    Repair(Box<RepairRequested>),
}

impl ReviewStep {
    pub fn read(event: &Occurrence) -> Option<Self> {
        let expectations = event.on().map(|found| Self::Expectations(owned(&found)));
        expectations
            .or_else(|| event.on().map(|found| Self::Scenario(owned(&found))))
            .or_else(|| event.on().map(|found| Self::Probe(owned(&found))))
            .or_else(|| event.on().map(|found| Self::Repair(owned(&found))))
    }

    pub fn incident_mut(&mut self) -> &mut Incident {
        match self {
            Self::Expectations(turn) => &mut turn.review.incident,
            Self::Scenario(turn) => &mut turn.review.incident,
            Self::Probe(turn) => &mut turn.review.incident,
            Self::Repair(turn) => &mut turn.review.incident,
        }
    }
}

fn owned<E: Event>(event: &On<E>) -> Box<E> {
    Box::new(E::clone(event))
}
