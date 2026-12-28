use std::collections::BTreeMap;

use serde_json::Value;
use tanuki::prelude::*;
use tanuki::schema::workflow::{WorkflowInvocation, WorkflowResult, WorkflowStepRun};
use tanuki_schedules::Recurrence;
use tanuki_schedules::events::ScheduleTriggered;
use tanuki_schedules::schema::ScheduleTiming;
use tanuki_workflows::schema::{Automation, OutputDelivery, WorkflowGraph, WorkflowStep};
use tanuki_workflows::{routing, triggers};

use crate::events::Incident;
use crate::evidence::clip;
use crate::schema::{EffectComparison, Expectations, Scenario, trigger_fields};

pub const CODE_REVIEW: &str = "Code execution requires review.";

pub enum Comparison {
    Same,
    Different,
    Open(EffectComparison),
}

pub enum Verdict {
    Passed,
    Failed(String),
    Open(EffectComparison),
    Asks { instruction: String, sample: String },
}

enum Trial {
    Delivered(Vec<String>),
    Failed(String),
    Asks { instruction: String, sample: String },
}

pub fn find_approval(base: &Automation, plan: &Automation) -> Result<Option<&'static str>> {
    if base.event_type != plan.event_type {
        return Ok(Some("Changing the source needs approval."));
    }

    if base.filter != plan.filter {
        if plan.event_type.as_str() == ScheduleTriggered::NAME {
            let (before, after) =
                (ScheduleTiming::from_filter(&base.filter)?, ScheduleTiming::from_filter(&plan.filter)?);

            if !keeps_frequency(&before, &after) {
                return Ok(Some("The proposed timer may increase frequency."));
            }
        } else if base.filter.in_conversation != plan.filter.in_conversation
            || !base.filter.conditions.iter().all(|condition| plan.filter.conditions.contains(condition))
        {
            return Ok(Some("The proposed filter can admit new events."));
        }
    }

    Ok(match (&base.graph, &plan.graph) {
        (Some(before), Some(after)) => find_wider_scope(before, after),
        (None, None) if base.instruction == plan.instruction => None,
        _ => Some("A tool-enabled turn may access data or perform additional actions."),
    })
}

fn keeps_frequency(before: &ScheduleTiming, after: &ScheduleTiming) -> bool {
    let fixed = |field: &str| field.bytes().all(|digit| digit.is_ascii_digit());
    let same_shape = match (&before.cron, &after.cron) {
        (Some(before), Some(after)) => {
            let before: Vec<_> = before.as_str().split_whitespace().collect();
            let after: Vec<_> = after.as_str().split_whitespace().collect();
            let mut fields = before.iter().zip(&after);
            before.len() == after.len()
                && fields.all(|(before, after)| before == after || (fixed(before) && fixed(after)))
        }
        (None, None) => true,
        _ => false,
    };

    before.timezone == after.timezone && same_shape
}

fn find_wider_scope(before: &WorkflowGraph, after: &WorkflowGraph) -> Option<&'static str> {
    let graphs = [before, after];
    let changed = before != after;

    if graphs.iter().any(|graph| graph.runs_code()) {
        return Some(CODE_REVIEW);
    }

    if deliveries(before) != deliveries(after) {
        return Some("Delivery scope changed.");
    }

    let external = |delivery| matches!(delivery, OutputDelivery::Plugin | OutputDelivery::Origin);
    if changed && after.outputs().any(|output| external(output.delivery)) {
        return Some("External delivery behaviour changed.");
    }

    if participants(before) != participants(after) {
        return Some("Participants or model call counts changed.");
    }

    let mut agents = graphs.iter().flat_map(|graph| graph.agents());
    if changed && agents.any(|agent| agent.examples.is_empty()) {
        return Some("A tool-enabled step or its inputs changed.");
    }

    None
}

fn deliveries(graph: &WorkflowGraph) -> Vec<(OutputDelivery, &str, &str, &str)> {
    let outputs = graph.outputs();
    let mut found: Vec<_> =
        outputs.map(|output| (output.delivery, &*output.plugin, &*output.target, &*output.title)).collect();
    found.sort_unstable();
    found
}

fn participants(graph: &WorkflowGraph) -> Vec<Uuid> {
    let mut found: Vec<_> = graph.bot_ids().collect();
    found.sort_unstable();
    found
}

pub fn find_source_error(plan: &Automation, expected: &Expectations) -> Result<Option<String>> {
    let source = &expected.source;

    if plan.event_type != source.event_type {
        let reason = format!("Expected source {}, found {}.", source.event_type, plan.event_type);
        return Ok(Some(reason));
    }

    if plan.event_type.as_str() != ScheduleTriggered::NAME {
        return Ok(None);
    }

    let actual = ScheduleTiming::from_filter(&plan.filter)?;
    let same = actual.cron.as_ref().map(Recurrence::as_str) == source.cron.as_deref()
        && actual.timezone.name() == source.timezone
        && actual.run_at == source.run_at;
    if same {
        return Ok(None);
    }

    let moment = source.run_at.map(|run_at| run_at.to_string());
    let wanted = source.cron.clone().or(moment).unwrap_or_default();
    Ok(Some(format!("Incorrect timer. Expected {wanted} in {}.", source.timezone)))
}

pub fn compare(case: &Scenario, actual: &[String], index: usize) -> Comparison {
    let mut expected: Vec<&str> = case.outputs.iter().map(|output| output.as_str()).collect();
    let mut delivered: Vec<&str> = actual.iter().map(String::as_str).collect();
    expected.sort_unstable();
    delivered.sort_unstable();

    if expected == delivered {
        return Comparison::Same;
    }

    if case.exact || expected.len() != delivered.len() {
        return Comparison::Different;
    }

    Comparison::Open(EffectComparison { case: case.clone(), actual: actual.to_vec(), index })
}

pub fn check_case(incident: &Incident, plan: &Automation, case: &Scenario, index: usize) -> Result<Verdict> {
    let sample = describe(plan, case);
    let fields = trigger_fields(&case.fields);
    let position = index + 1;

    if plan.event_type.as_str() != ScheduleTriggered::NAME && !triggers::accepts(&plan.filter, &fields) {
        return Ok(match case.outputs.is_empty() {
            true => Verdict::Passed,
            false => Verdict::Failed(format!("Filter excluded required case {position}: {sample}.")),
        });
    }

    let trial = match (&plan.graph, &plan.instruction) {
        (Some(graph), _) => run_graph(incident, graph, &sample)?,
        (None, None) => Trial::Failed("Missing scheduled instruction.".to_owned()),
        (None, Some(instruction)) if incident.observed.is_empty() => {
            Trial::Asks { instruction: instruction.to_string(), sample: sample.clone() }
        }
        (None, Some(_)) => Trial::Delivered(incident.observed.clone()),
    };
    let actual = match trial {
        Trial::Delivered(actual) => actual,
        Trial::Failed(reason) => return Ok(Verdict::Failed(reason)),
        Trial::Asks { instruction, sample } => return Ok(Verdict::Asks { instruction, sample }),
    };

    Ok(match compare(case, &actual, index) {
        Comparison::Same => Verdict::Passed,
        Comparison::Open(comparison) => Verdict::Open(comparison),
        Comparison::Different => {
            let expected: Vec<_> = case.outputs.iter().map(|output| output.as_str()).collect();
            let (sample, actual) = (clip(&sample, 350), clip(&format!("{actual:?}"), 350));
            Verdict::Failed(format!("Case {position} on {sample} expected {expected:?}, got {actual}."))
        }
    })
}

fn describe(plan: &Automation, case: &Scenario) -> String {
    let source = ("event".to_owned(), plan.event_type.as_str().into());
    let event = triggers::render([source].into_iter().chain(trigger_fields(&case.fields)));

    match (&case.tool, &case.observation) {
        (_, None) => event,
        (Some(tool), Some(result)) => format!("{event}\nSynthetic tool result for {tool}: {result}"),
        (None, Some(result)) => format!("{event}\nSynthetic tool result: {}", Value::from(result.as_str())),
    }
}

fn run_graph(incident: &Incident, graph: &WorkflowGraph, sample: &str) -> Result<Trial> {
    let mut observed = incident.observed.iter();
    let mut delivered = Vec::new();
    let mut results = BTreeMap::new();

    for step in graph.ordered() {
        if let WorkflowStep::Trigger(trigger) = step {
            let text = trigger.text.as_deref().unwrap_or(sample);
            results.insert(trigger.id.clone(), WorkflowResult::text(text));
            continue;
        }

        let inputs = routing::inputs(graph, step, &results);
        if inputs.is_empty() {
            continue;
        }

        let run = WorkflowStepRun {
            workflow_id: incident.workflow_id,
            run_id: incident.workflow_id,
            step_id: step.id().clone(),
        };
        let invocation = WorkflowInvocation { title: String::new(), step: run, inputs };

        let result = match step {
            WorkflowStep::Trigger(_) => continue,
            WorkflowStep::Code(_) => {
                let reason = "Cannot establish behaviour of executable code in a model-only simulation.";
                return Ok(Trial::Failed(reason.to_owned()));
            }
            WorkflowStep::Output(_) => {
                delivered.push(invocation.text(false)?);
                invocation.result()?
            }
            WorkflowStep::Agent(agent) => {
                let Some(answer) = observed.next() else {
                    let instruction = agent.instruction.to_string();
                    return Ok(Trial::Asks { instruction, sample: invocation.text(true)? });
                };
                let allowed = agent.examples.iter().any(|example| *example.expected == **answer);

                if !agent.examples.is_empty() && !allowed {
                    let reason = format!("Invalid decision label on {}: {:?}.", agent.id, clip(answer, 200));
                    return Ok(Trial::Failed(reason));
                }

                WorkflowResult::text(answer)
            }
        };
        results.insert(step.id().clone(), result);
    }

    Ok(Trial::Delivered(delivered))
}
