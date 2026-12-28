use std::collections::HashSet;
use std::sync::LazyLock;

use chrono::TimeDelta;
use regex::Regex;
use serde_json::Value;
use tanuki::prelude::*;
use tanuki_schedules::events::ScheduleTriggered;
use tanuki_workflows::events::{StepBlocked, StepCompleted};
use tanuki_workflows::runs::{RunTrace, StepOutcome};
use tanuki_workflows::schema::WorkflowGraph;

use crate::events::Incident;
use crate::schema::{FieldValue, Fields, RunEvidence, Scenario};

pub const REDACTED: &str = "[redacted]";
const MAX_TEXT: usize = 500;

static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| {
    let words = "bearer |password|authorization|private.key|api.key|secret|token|cookie";
    Regex::new(&format!(r"(?i){words}|https?://[^ ]+\?")).expect("a valid pattern")
});

pub fn clip(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

pub fn redacted(text: &str) -> String {
    if SENSITIVE.is_match(text) { REDACTED.to_owned() } else { clip(text, MAX_TEXT) }
}

fn is_intact(text: &str) -> bool {
    redacted(text) == text
}

pub fn collect(trace: &RunTrace) -> RunEvidence {
    let mut complete = true;
    let mut fields = Fields::new();

    for (name, value) in &trace.fields {
        let value = read_field(value);
        let text = match &value {
            Some(Some(FieldValue::Text(text))) => text,
            _ => "",
        };
        complete &= value.is_some() && is_intact(name) && is_intact(text);

        if let Some(value) = value.filter(|_| is_intact(name)) {
            fields.insert(name.clone(), value.map(redact_field));
        }
    }

    let delivered = || trace.steps.iter().filter(|step| step.delivers);
    let receipts =
        delivered().filter_map(|step| Some(format!("{} {}", step.step_id, step.receipt.as_ref()?)));

    RunEvidence {
        complete,
        trigger: trace.trigger.to_owned(),
        matched: Some(trace.matched),
        fields,
        steps: trace.steps.iter().map(|step| (step.step_id.to_string(), describe(step))).collect(),
        outputs: delivered().map(|step| redacted(&step.text)).collect(),
        receipts: receipts.collect(),
    }
}

fn read_field(value: &Value) -> Option<Option<FieldValue>> {
    serde_json::from_value(value.clone()).ok()
}

fn redact_field(value: FieldValue) -> FieldValue {
    match value {
        FieldValue::Text(text) => FieldValue::Text(redacted(&text)),
        value => value,
    }
}

fn describe(step: &StepOutcome) -> String {
    if step.text.is_empty() {
        return step.state.to_owned();
    }

    format!("{} {}", step.state, redacted(&step.text))
}

pub fn confirms(observed: &RunEvidence) -> bool {
    observed.complete && observed.matched == Some(true) && observed.receipts.len() == observed.outputs.len()
}

pub fn blocked_steps(observed: &RunEvidence) -> Vec<&str> {
    let blocked = observed.steps.iter().filter(|(_, state)| state.starts_with(StepBlocked::NAME));
    blocked.map(|(step_id, _)| step_id.as_str()).collect()
}

pub fn recovered(incident: &Incident, observed: &RunEvidence, case: Option<&Scenario>) -> bool {
    let Some(failed) = incident.evidence.as_ref().filter(|_| confirms(observed)) else {
        return false;
    };
    let blocked = blocked_steps(failed);
    let completed = |step_id: &&str| {
        observed.steps.get(*step_id).is_some_and(|state| state.starts_with(StepCompleted::NAME))
    };

    if !blocked.iter().all(completed) {
        return false;
    }

    match case {
        Some(case) => is_same_decision(incident, failed, case),
        None => !blocked.is_empty() && !observed.receipts.is_empty() && failed.fields == observed.fields,
    }
}

pub fn matching_case<'a>(
    origin: &Occurrence,
    incident: &'a Incident,
    observed: &RunEvidence,
    graph: &WorkflowGraph,
) -> Result<Option<&'a Scenario>> {
    if incident.expectations.is_none() {
        return Ok(None);
    }

    if let Some(fired) = origin.on::<ScheduleTriggered>() {
        return find_timer_case(&fired, incident);
    }

    let direct = graph.direct();
    Ok(incident.known_cases().find(|case| {
        case.observation.is_none()
            && (direct || !case.fields.is_empty())
            && is_same_decision(incident, observed, case)
    }))
}

fn find_timer_case<'a>(fired: &ScheduleTriggered, incident: &'a Incident) -> Result<Option<&'a Scenario>> {
    let Some(expected) = &incident.expectations else {
        return Ok(None);
    };

    if fired.manual || incident.known_cases().any(|case| case.observation.is_some()) {
        return Ok(None);
    }

    if expected.source.timing()?.next_after(fired.at - TimeDelta::seconds(1))? != fired.at {
        return Ok(None);
    }

    let outcomes: HashSet<_> = incident.known_cases().map(|case| &case.outputs).collect();
    Ok(incident.known_cases().next().filter(|_| outcomes.len() == 1))
}

fn is_same_decision(incident: &Incident, observed: &RunEvidence, case: &Scenario) -> bool {
    let decisive: Vec<&str> = match case.decision_fields.as_slice() {
        [] => case.fields.keys().map(String::as_str).collect(),
        fields => fields.iter().map(String::as_str).collect(),
    };
    let filtered = incident.plan.iter().flat_map(|plan| &plan.filter.conditions);
    let mut required = decisive.into_iter().chain(filtered.map(|condition| condition.field.as_str()));

    required.all(|field| match (observed.fields.get(field), case.fields.get(field)) {
        (Some(actual), Some(expected)) => actual == expected,
        _ => false,
    })
}
