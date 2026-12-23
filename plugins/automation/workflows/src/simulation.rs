use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use tanuki::schema::workflow::{StepId, WorkflowResult};

use crate::routing;
use crate::schema::{
    ConditionOperator, ConnectionCondition, Operand, SimulationCase, SimulationCreate, SimulationDetail,
    SimulationResult, SimulationRun, WorkflowGraph, WorkflowStep,
};

const MAX_PROBES: usize = 32;

pub fn simulate(request: &SimulationCreate) -> SimulationDetail {
    let graph = &request.graph;
    let bypassed = graph.outputs().filter(|output| {
        let connection = &output.connection;
        let conditional = !connection.input_conditions.is_empty();
        conditional && connection.input_conditions.len() < connection.inputs.len()
    });
    let mut errors: Vec<_> = bypassed
        .map(|output| {
            format!(
                "{} has an unconditional input that bypasses its condition. \
                Gate every input or use one conditional input.",
                output.id
            )
        })
        .collect();

    let probes = if request.cases.is_empty() { probe_conditions(graph) } else { Vec::new() };
    let mut runs = Vec::new();

    for case in request.cases.iter().chain(&probes) {
        if case.results.keys().chain(&case.blocked).any(|id| graph.find(id).is_none()) {
            errors.push(format!("{} references an unknown step.", case.name));
            continue;
        }

        let run = trace(graph, case);

        if let Some(expected) = &case.expected_outputs
            && expected.iter().collect::<BTreeSet<_>>() != run.outputs.iter().collect()
        {
            errors.push(format!(
                "{} expected {} but reached {}.",
                case.name,
                listed(expected),
                listed(&run.outputs)
            ));
        }

        runs.push(run);
    }

    SimulationDetail { runs, errors }
}

fn listed(steps: &[StepId]) -> String {
    let quoted: Vec<_> = steps.iter().map(|step| format!("'{step}'")).collect();
    format!("[{}]", quoted.join(", "))
}

fn probe_conditions(graph: &WorkflowGraph) -> Vec<SimulationCase> {
    let connections =
        graph.steps().iter().filter_map(|step| Some((step.id(), &step.connection()?.input_conditions)));
    let conditions =
        connections.flat_map(|(step, conditions)| conditions.iter().map(move |found| (step, found)));
    let probes = conditions.filter_map(|(step, (source, condition))| {
        let results = BTreeMap::from([(source.clone(), satisfy(condition)?)]);
        Some(SimulationCase { results, ..SimulationCase::new(format!("{source} → {step}")) })
    });

    [SimulationCase::new("Empty results")].into_iter().chain(probes).take(MAX_PROBES).collect()
}

fn satisfy(condition: &ConnectionCondition) -> Option<SimulationResult> {
    let value = match (&condition.value, condition.operator) {
        (None, ConditionOperator::Exists) => true.into(),
        (None, _) => return None,
        (Some(Operand::Integer(limit)), ConditionOperator::GreaterThan) => limit.saturating_add(1).into(),
        (Some(Operand::Integer(limit)), ConditionOperator::LessThan) => limit.saturating_sub(1).into(),
        (Some(Operand::Integer(number)), _) => (*number).into(),
        (Some(Operand::Decimal(limit)), ConditionOperator::GreaterThan) => (limit + 1.0).into(),
        (Some(Operand::Decimal(limit)), ConditionOperator::LessThan) => (limit - 1.0).into(),
        (Some(Operand::Decimal(number)), _) => (*number).into(),
        (Some(Operand::Flag(flag)), _) => (*flag).into(),
        (Some(Operand::Text(text)), _) => text.as_str().into(),
    };
    let mut path = condition.field.as_ref()?.split('.');

    if path.next() == Some("data") {
        let data = path.rfold(value, |value, key| json!({ key: value }));
        return Some(SimulationResult { data, ..SimulationResult::default() });
    }

    let text = match value {
        Value::String(text) => text,
        _ => "True".to_owned(),
    };
    Some(SimulationResult { text, ..SimulationResult::default() })
}

fn trace(graph: &WorkflowGraph, case: &SimulationCase) -> SimulationRun {
    let mut results = BTreeMap::new();
    let mut skipped = BTreeSet::new();
    let mut blocked = BTreeSet::new();
    let mut ran = Vec::new();
    let mut outputs = Vec::new();

    for step in graph.ordered() {
        let id = step.id();

        if step.inputs().iter().any(|input| blocked.contains(input)) {
            blocked.insert(id.clone());
            continue;
        }
        if step.connection().is_some() && routing::inputs(graph, step, &results).is_empty() {
            skipped.insert(id.clone());
            continue;
        }
        if case.blocked.contains(id) {
            blocked.insert(id.clone());
            continue;
        }

        if matches!(step, WorkflowStep::Output(_)) {
            outputs.push(id.clone());
        }

        let SimulationResult { text, data } = case.results.get(id).cloned().unwrap_or_default();
        results.insert(id.clone(), WorkflowResult { data, ..WorkflowResult::text(text) });
        ran.push(id.clone());
    }

    SimulationRun {
        name: case.name.clone(),
        ran,
        skipped: skipped.into_iter().collect(),
        blocked: blocked.into_iter().collect(),
        outputs,
    }
}
