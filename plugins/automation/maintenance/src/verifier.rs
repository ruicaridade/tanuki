use serde::de::DeserializeOwned;
use tanuki::prelude::*;
use tanuki::queries::{bot as bots, user as users};
use tanuki::schema::parse;
use tanuki::services::Models;
use tanuki_schedules::events::{ScheduleTriggered, TimerReviewRequested};
use tanuki_workflows::events::WorkflowReviewRequested;
use tanuki_workflows::library::WorkflowLibrary;
use tanuki_workflows::publisher::WorkflowPublisher;
use tanuki_workflows::revisions::WorkflowRevisions;
use tanuki_workflows::schema::{SimulationCreate, WorkflowGraph};
use tanuki_workflows::simulation::simulate;

use crate::errors::AnswerError;
use crate::events::{
    ApprovalRequired, Consultation, ExpectationsRequested, Incident, ProbeRequested, Question,
    RepairExhausted, Review, ReviewTurn, ScenarioRequested, SimulationCompleted, VerificationInconclusive,
    VerificationRequested,
};
use crate::evidence::clip;
use crate::policy::MaintenancePolicy;
use crate::reviews::Reviews;
use crate::schema::{
    AcceptanceCases, AcceptanceRule, EffectVerdict, Expectations, ExpectedEffect, MAX_FIELDS, Scenario,
};
use crate::verification::{self, Verdict};
use crate::{acceptance, contracts};

const MAX_ANSWER: usize = 4000;

enum Finding {
    Judged(bool),
    Expected(ExpectedEffect),
    Frozen(Expectations),
    Unclear(&'static str),
}

#[derive(Service)]
pub struct Verifier {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
    policy: Dep<MaintenancePolicy>,
    reviews: Dep<Reviews>,
    library: Dep<WorkflowLibrary>,
    publisher: Dep<WorkflowPublisher>,
    revisions: Dep<WorkflowRevisions>,
    models: Dep<dyn Models>,
}

impl Verifier {
    pub async fn accept_workflow(&self, request: &WorkflowReviewRequested) -> Result {
        let conversation = request.authoring_conversation.clone();
        self.accept(request.workflow_id, request.revision_id, conversation).await
    }

    pub async fn accept_timer(&self, request: &On<TimerReviewRequested>) -> Result {
        let Some(cause_id) = request.envelope().causation_id else {
            return Ok(());
        };
        let source = self.events.get_as::<BotTurnRequested>(cause_id).await?.filter(|source| {
            source.turn.initiator_user_id == Some(request.user_id) && source.turn.bot_id == request.bot_id
        });
        let user = users::find_user(&self.db, request.user_id).await?;
        let (Some(source), Some(user)) = (source, user) else {
            return Ok(());
        };

        let subscription = request.subscription.clone();
        let (draft_id, created_at) = (request.draft_id, request.occurred_at());
        let revision = self
            .publisher
            .stage(draft_id, request.bot_id, &user, subscription, created_at, source.occurrence())
            .await?;
        self.accept(draft_id, revision.id, Some(source.turn.conversation_key.clone())).await
    }

    async fn accept(&self, workflow_id: Uuid, revision_id: Uuid, conversation: Option<String>) -> Result {
        let Some(workflow) = self.revisions.find_locked(workflow_id).await? else {
            return Ok(());
        };
        let Some(revision) = workflow.revision.as_ref().filter(|revision| revision.id == revision_id) else {
            return Ok(());
        };

        let (occurrence, failure) = if workflow.draft {
            ("activation".to_owned(), "Verification before activation failed.")
        } else {
            (format!("maintenance:{revision_id}"), "Maintenance check failed.")
        };
        let incident = Incident::about(&workflow, revision.user_id, occurrence, failure)?;
        let request = VerificationRequested {
            incident: Incident { initial: true, ..incident },
            authoring_conversation: conversation,
        };
        self.reviews.advance(request.draft().correlated(Uuid::now_v7())).await
    }

    pub async fn verify(&self, request: &On<VerificationRequested>) -> Result {
        let incident = &request.incident;
        if !self.reviews.is_active(request.id(), incident).await? {
            return Ok(());
        }

        let bot = bots::find_bot_by_id(&self.db, incident.bot_id).await?;
        let user = users::find_user(&self.db, incident.user_id).await?;
        let (Some(bot), Some(user)) = (bot, user) else {
            return Ok(());
        };

        if incident.draft && incident.candidate.as_ref().is_some_and(WorkflowGraph::runs_code) {
            let approval = Some(verification::CODE_REVIEW.to_owned());
            let incident = Incident { approval, ..incident.clone() };
            return self.reviews.advance(ApprovalRequired { incident }.draft()).await;
        }

        let options = self.library.authoring(&bot, &user).await?;
        let consultation = contracts::catalogue(&self.context.registry, &options, &incident.intent);
        self.consult(incident.clone(), consultation).await
    }

    pub async fn reproduce(&self, incident: Incident) -> Result {
        if !is_reproducible(&incident) {
            let reason = "The failed input could not be safely reproduced. Review the run.";
            return self.leave_open(incident, reason).await;
        }

        if self.policy.is_exhausted(&incident) {
            return self.reviews.advance(RepairExhausted { incident }.draft()).await;
        }

        let known = list_known_outcomes(&incident);
        if known.iter().any(|case| known.iter().any(|other| disagree(case, other))) {
            let reason = "Conflicting expectations for the failed input. Review the run.";
            return self.leave_open(incident, reason).await;
        }

        let Some(case) = known.iter().find(|case| case.exact).or(known.first()) else {
            return self.consult(incident, Consultation::about_occurrence()).await;
        };
        let effect = ExpectedEffect {
            exact: case.exact,
            decision_fields: case.decision_fields.clone(),
            outputs: Some(case.outputs.clone()),
        };
        let regression = acceptance::regression(&incident, effect)?;
        self.replay(incident, regression).await
    }

    pub async fn simulate(&self, incident: Incident, index: usize) -> Result {
        if let Some(graph) = &incident.candidate {
            if let Some(error) = find_structural_error(graph) {
                return self.conclude(incident, Some(error)).await;
            }

            if index < graph.examples().count() {
                return self.ask(ProbeRequested { review: Review::of(incident), index }).await;
            }
        }

        let simplified = Some(&incident)
            .filter(|incident| incident.baseline_failure.is_some() && incident.changed())
            .and_then(acceptance::simplify)
            .filter(|simpler| {
                simpler.candidate.as_ref().is_some_and(|graph| find_structural_error(graph).is_none())
            });
        self.check_cases(simplified.unwrap_or(incident), 0).await
    }

    pub async fn retry(&self, request: ExpectationsRequested, reason: &str) -> Result {
        let ExpectationsRequested { review, consultation } = request;
        let verifier = consultation.verifier_model_id.as_deref().unwrap_or("default");
        let incident = review.incident.noting(format!("Verifier {verifier}: {reason}"));

        let retried = consultation.feedback.is_some();
        if self.policy.is_spent(&incident) || (retried && consultation.fallback_model_id.is_none()) {
            return self.reviews.advance(VerificationInconclusive::new(incident).draft()).await;
        }

        let consultation = consultation.retried(reason.to_owned());
        self.reviews.ask(ExpectationsRequested { review: Review::of(incident), consultation }).await
    }

    pub async fn receive_expectations(&self, request: ExpectationsRequested, text: &str) -> Result {
        let finding = match self.read(&request, text) {
            Ok(finding) => finding,
            Err(error) => return self.retry(request, &clip(&error.to_string(), 300)).await,
        };
        let ExpectationsRequested { review: Review { incident, .. }, consultation } = request;

        match (finding, consultation.comparison) {
            (Finding::Unclear(reason), _) => self.leave_open(incident, reason).await,
            (Finding::Judged(true), Some(comparison)) => {
                let next = comparison.index + 1;
                let mut incident = Incident { observed: Vec::new(), ..incident };
                incident.accepted.push(comparison);
                self.check_cases(incident, next).await
            }
            (Finding::Judged(_), _) => {
                let error = "The delivered content failed the requested meaning or literal wording.";
                self.conclude(incident, Some(error.to_owned())).await
            }
            (Finding::Expected(effect), _) => {
                let regression = acceptance::regression(&incident, effect)?;
                self.replay(incident, regression).await
            }
            (Finding::Frozen(holdout), _) if incident.expectations.is_some() => {
                self.simulate(Incident { holdout: Some(holdout), ..incident }, 0).await
            }
            (Finding::Frozen(expected), comparison) => {
                let incident = Incident { expectations: Some(expected), ..incident };
                let consultation = Consultation { comparison, feedback: None, ..consultation };
                self.ask(ExpectationsRequested { review: Review::of(incident), consultation }).await
            }
        }
    }

    pub async fn receive_scenario(
        &self,
        request: ScenarioRequested,
        reply: Result<String, String>,
    ) -> Result {
        let mut incident = request.review.incident;

        match reply {
            Ok(text) => {
                incident.observed.push(clip(&text, MAX_ANSWER));
                self.check_cases(incident, request.index).await
            }
            Err(failure) => {
                let inconclusive = VerificationInconclusive::new(incident.noting(failure));
                self.reviews.advance(inconclusive.draft()).await
            }
        }
    }

    pub async fn receive_probe(&self, request: ProbeRequested, reply: Result<String, String>) -> Result {
        let ProbeRequested { review: Review { incident, .. }, index } = request;
        let text = match reply {
            Ok(text) => text,
            Err(failure) => {
                let incident = incident.noting(format!("Probe could not run: {failure}"));
                return self.reviews.advance(VerificationInconclusive::new(incident).draft()).await;
            }
        };
        let probed = incident.candidate.as_ref().and_then(|graph| graph.examples().nth(index));
        let Some((agent, example)) = probed else {
            return Ok(());
        };

        if text != example.expected.as_str() {
            let (step, expected, actual) = (&agent.id, example.expected.as_str(), clip(&text, 500));
            let position = index + 1;
            let error = format!("Step {step}, example {position} expected {expected:?}, got {actual:?}.");
            return self.conclude(incident, Some(error)).await;
        }

        self.simulate(incident, index + 1).await
    }

    async fn consult(&self, incident: Incident, consultation: Consultation) -> Result {
        let Some(bot) = bots::find_bot_by_id(&self.db, incident.bot_id).await? else {
            return Ok(());
        };

        let models = self.models.catalog().await?;
        let verifier = models.find_for(&bot).map(|model| self.policy.verifier(&model.model_id));
        let fallbacks = &self.policy.verifier_fallbacks;
        let consultation = Consultation {
            fallback_model_id: verifier.as_ref().and_then(|verifier| fallbacks.get(verifier)).cloned(),
            verifier_model_id: verifier,
            ..consultation
        };
        self.ask(ExpectationsRequested { review: Review::of(incident), consultation }).await
    }

    async fn ask<E: Event + ReviewTurn>(&self, turn: E) -> Result {
        if self.policy.is_spent(turn.incident()) {
            let incident = turn.incident().clone();
            return self.reviews.advance(RepairExhausted { incident }.draft()).await;
        }

        self.reviews.ask(turn).await
    }

    async fn conclude(&self, incident: Incident, error: Option<String>) -> Result {
        self.reviews.advance(SimulationCompleted { incident, error }.draft()).await
    }

    async fn leave_open(&self, incident: Incident, reason: &str) -> Result {
        let inconclusive = VerificationInconclusive { incident, reason: reason.to_owned() };
        self.reviews.advance(inconclusive.draft()).await
    }

    async fn replay(&self, mut incident: Incident, regression: Scenario) -> Result {
        incident.regressions.retain(|prior| *prior != regression);
        incident.regressions.insert(0, regression);
        self.check_cases(incident, 0).await
    }

    async fn check_cases(&self, mut incident: Incident, first: usize) -> Result {
        let (Some(plan), Some(expected)) = (incident.plan.clone(), incident.expectations.clone()) else {
            return self.reviews.advance(VerificationInconclusive::new(incident).draft()).await;
        };

        if let Some(error) = find_source_error(&incident, &expected) {
            return self.conclude(incident, Some(error)).await;
        }

        let thorough = incident.initial || incident.changed();
        let cases: Vec<Scenario> = if thorough {
            incident.known_cases().cloned().collect()
        } else {
            incident.regressions.iter().take(1).cloned().collect()
        };
        let independent =
            if thorough { cases.len() - incident.independent_cases().len() } else { cases.len() };

        for (index, case) in cases.iter().enumerate().skip(first) {
            match verification::check_case(&incident, &plan, case, index)? {
                Verdict::Passed => incident.observed.clear(),
                Verdict::Asks { instruction, sample } => {
                    let review = Review::of(incident);
                    return self.ask(ScenarioRequested { review, index, instruction, sample }).await;
                }
                Verdict::Open(comparison) => {
                    return self.consult(incident, Consultation::about_content(comparison)).await;
                }
                Verdict::Failed(error) => {
                    incident.observed.clear();
                    let hidden =
                        "An independent check failed. Reconsider the requested behaviour and boundaries.";
                    let error = if index < independent { error } else { hidden.to_owned() };
                    return self.conclude(incident, Some(error)).await;
                }
            }
        }

        self.conclude(incident, None).await
    }

    fn read(&self, request: &ExpectationsRequested, text: &str) -> Result<Finding, AnswerError> {
        match request.consultation.question() {
            Question::Content(_) => read_verdict(text).map(Finding::Judged),
            Question::Occurrence => {
                let effect: ExpectedEffect = read_answer(text)?;
                Ok(match effect.outputs {
                    Some(_) => Finding::Expected(effect),
                    None => Finding::Unclear("Clarify the expected result for the failed input."),
                })
            }
            Question::Cases => {
                let spec: AcceptanceCases = read_answer(text)?;
                if spec.rule == AcceptanceRule::Unclear {
                    let reason = "Confirm the intended trigger, conditions and destination.";
                    return Ok(Finding::Unclear(reason));
                }

                contracts::check(&self.context.registry, &spec, &request.consultation)?;
                let expected = acceptance::freeze(spec)?;

                if let Some(primary) = &request.review.incident.expectations {
                    acceptance::check_holdout(primary, &expected)?;
                }

                Ok(Finding::Frozen(expected))
            }
        }
    }
}

pub fn read_answer<T>(text: &str) -> Result<T, AnswerError>
where
    T: DeserializeOwned + garde::Validate<Context = ()>,
{
    let answer = serde_json::from_str(text).map_err(|_| AnswerError::Unreadable)?;
    parse(answer).map_err(|_| AnswerError::Unreadable)
}

pub fn read_verdict(text: &str) -> Result<bool, AnswerError> {
    let verdict: EffectVerdict = read_answer(text)?;
    let reason = "Unable to establish whether the content satisfies the request.";
    verdict.matches.ok_or_else(|| AnswerError::because(reason))
}

fn find_structural_error(graph: &WorkflowGraph) -> Option<String> {
    let request = SimulationCreate { graph: graph.clone(), cases: Vec::new() };
    let errors = simulate(&request).errors;
    (!errors.is_empty()).then(|| errors.join(" "))
}

fn find_source_error(incident: &Incident, expected: &Expectations) -> Option<String> {
    let plan = incident.plan.as_ref()?;
    let Ok(error) = verification::find_source_error(plan, expected) else {
        return Some("Invalid timer specification.".to_owned());
    };
    let repaired = incident.baseline_failure.is_some() && incident.changed();
    let ignored = |condition| !plan.filter.conditions.contains(condition);

    if error.is_none() && repaired && expected.condition.as_ref().is_some_and(ignored) {
        let reason = "Apply the comparison in filter.conditions. Preserve the decision examples.";
        return Some(reason.to_owned());
    }

    error
}

fn is_reproducible(incident: &Incident) -> bool {
    let (Some(observed), Some(expected), Some(_)) =
        (&incident.evidence, &incident.expectations, &incident.holdout)
    else {
        return false;
    };

    observed.complete
        && observed.matched == Some(true)
        && observed.fields.len() <= MAX_FIELDS
        && observed.trigger == expected.source.event_type.as_str()
        && incident.frozen_cases().all(|case| case.observation.is_none())
}

fn list_known_outcomes(incident: &Incident) -> Vec<&Scenario> {
    let Some(observed) = &incident.evidence else {
        return Vec::new();
    };
    let timed = observed.trigger == ScheduleTriggered::NAME;
    incident.known_cases().filter(|case| timed || case.fields == observed.fields).collect()
}

fn disagree(case: &Scenario, other: &Scenario) -> bool {
    case.outputs.len() != other.outputs.len() || (case.exact && other.exact && case.outputs != other.outputs)
}
