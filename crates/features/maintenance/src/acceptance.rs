use std::collections::{BTreeSet, HashSet};

use tanuki::prelude::*;
use tanuki::schema::subscription::{
    ConditionValue, SubscriptionCondition, SubscriptionFilter, SubscriptionInstruction,
};
use tanuki_schedules::events::ScheduleTriggered;
use tanuki_workflows::schema::{
    AgentStep, Automation, ConditionOperator, Connection, Operand, OutputDelivery, OutputStep, TEXT_FIELD,
    TriggerStep, WorkflowGraph, WorkflowStep,
};
use tanuki_workflows::triggers;

use crate::errors::AnswerError;
use crate::events::Incident;
use crate::schema::{
    AcceptanceCases, AcceptanceInput, AcceptanceRule, Expectations, ExpectedEffect, FieldValue, Fields,
    MAX_FIELDS, Scenario, trigger_fields,
};

const DIRECT_STEPS: usize = 3;

pub fn freeze(spec: AcceptanceCases) -> Result<Expectations, AnswerError> {
    if spec.rule == AcceptanceRule::Conditional && !spec.cases.iter().any(|case| case.boundary) {
        return Err(AnswerError::because("Conditional checks need an explicit boundary case."));
    }

    let cases = spec.cases.into_iter().map(|case| read_case(case, spec.exact));
    let mut cases = cases.collect::<Result<Vec<_>, _>>()?;
    check_outcomes(spec.rule, &cases)?;

    if (spec.rule == AcceptanceRule::Filter) != spec.condition.is_some() {
        return Err(AnswerError::because("Specify a comparison only for a filter."));
    }

    if spec.source.event_type.as_str() == ScheduleTriggered::NAME {
        spec.source.timing().map_err(|_| AnswerError::Unreadable)?;

        if spec.condition.is_some() {
            return Err(AnswerError::because("Timers cannot have event filters."));
        }
    } else if spec.source.cron.is_some() || spec.source.run_at.is_some() {
        return Err(AnswerError::because("Unexpected timer fields."));
    }

    if let Some(condition) = &spec.condition {
        add_neighbours(&mut cases, condition)?;
    }

    Ok(Expectations { source: spec.source, cases, condition: spec.condition })
}

fn read_case(case: AcceptanceInput, exact: bool) -> Result<Scenario, AnswerError> {
    let count = case.fields.len();
    let fields: Fields = case.fields.into_iter().map(|field| (field.name, field.value)).collect();

    if fields.len() != count {
        return Err(AnswerError::because("Duplicate trigger field."));
    }

    Ok(Scenario {
        exact,
        decision_fields: Vec::new(),
        tool: case.tool,
        fields,
        observation: case.observation,
        outputs: case.outputs,
    })
}

fn check_outcomes(rule: AcceptanceRule, cases: &[Scenario]) -> Result<(), AnswerError> {
    let outcomes: HashSet<_> = cases.iter().map(|case| &case.outputs).collect();

    if rule == AcceptanceRule::Unclear || outcomes.iter().all(|outputs| outputs.is_empty()) {
        return Err(AnswerError::because("No positive acceptance case."));
    }

    if rule == AcceptanceRule::Unconditional {
        if cases.iter().any(|case| case.contradicts(&cases[0])) {
            return Err(AnswerError::because("Conflicting unconditional outcomes."));
        }
    } else if outcomes.len() < 2 {
        return Err(AnswerError::because("Conditional rules need both outcomes."));
    }

    let conflicts = |(index, case): (usize, &Scenario)| {
        cases[..index].iter().any(|prior| case.same_input(prior) && case.contradicts(prior))
    };
    if cases.iter().enumerate().any(conflicts) {
        return Err(AnswerError::because("Conflicting outcomes for the same input."));
    }

    Ok(())
}

fn add_neighbours(cases: &mut Vec<Scenario>, condition: &SubscriptionCondition) -> Result<(), AnswerError> {
    let outcomes: HashSet<_> = cases.iter().map(|case| &case.outputs).collect();
    let sizes: BTreeSet<_> = outcomes.iter().map(|outputs| outputs.len()).collect();
    let exact = cases.iter().any(|case| case.exact);
    let delivered = cases.iter().find(|case| !case.outputs.is_empty()).cloned();
    let Some(positive) =
        delivered.filter(|_| sizes == BTreeSet::from([0, 1]) && (!exact || outcomes.len() == 2))
    else {
        return Err(AnswerError::because("A filter needs one fixed message and silence."));
    };

    let field = condition.field.as_str();
    let filter = SubscriptionFilter { conditions: vec![condition.clone()], in_conversation: false };
    let accepts = |fields: &Fields| triggers::accepts(&filter, &trigger_fields(fields));
    let consistent = |case: &Scenario| {
        case.observation.is_none()
            && case.fields.contains_key(field)
            && accepts(&case.fields) != case.outputs.is_empty()
    };

    if !cases.iter().all(consistent) {
        return Err(AnswerError::because("Comparison contradicts the supplied examples."));
    }

    if matches!(positive.fields.get(field), Some(Some(FieldValue::Integer(_)))) {
        return Ok(());
    }

    for value in neighbours(condition.value.as_ref())? {
        let mut sample = positive.clone();
        sample.fields.insert(field.to_owned(), Some(value));

        if !accepts(&sample.fields) {
            sample.outputs.clear();
        }
        if !cases.contains(&sample) {
            cases.push(sample);
        }
    }

    Ok(())
}

fn neighbours(value: Option<&ConditionValue>) -> Result<Vec<FieldValue>, AnswerError> {
    match value {
        Some(ConditionValue::Flag(flag)) => Ok(vec![FieldValue::Flag(*flag), FieldValue::Flag(!flag)]),
        Some(ConditionValue::Text(text)) if !text.trim().is_empty() => {
            let near =
                [text.clone(), swap_case(text), capitalize(text), format!("{text}x"), format!("x{text}")];
            Ok(near.map(FieldValue::Text).into())
        }
        _ => Err(AnswerError::because("Missing comparison value.")),
    }
}

fn swap_case(text: &str) -> String {
    text.chars()
        .flat_map(|letter| match letter.is_uppercase() {
            true => letter.to_lowercase().collect::<Vec<_>>(),
            false => letter.to_uppercase().collect(),
        })
        .collect()
}

fn capitalize(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters.as_str().to_lowercase().chars()).collect()
}

pub fn check_holdout(primary: &Expectations, holdout: &Expectations) -> Result<(), AnswerError> {
    if primary.source != holdout.source {
        return Err(AnswerError::because("Independent checks disagree on the source or timing."));
    }

    if primary.exact() != holdout.exact() {
        let reason = "Independent checks disagree on whether the user requires literal wording.";
        return Err(AnswerError::because(reason));
    }

    let disputed =
        |case: &Scenario| holdout.cases.iter().any(|other| case.same_input(other) && case.contradicts(other));
    if primary.cases.iter().any(disputed) {
        return Err(AnswerError::because("Independent checks disagree on the expected result."));
    }

    Ok(())
}

pub fn regression(incident: &Incident, effect: ExpectedEffect) -> Result<Scenario, AnswerError> {
    let (Some(evidence), Some(outputs)) = (&incident.evidence, effect.outputs) else {
        return Err(AnswerError::because("Missing evidence or expected effect."));
    };
    let frozen = || incident.expectations.iter().chain(&incident.holdout);
    let filtered = incident.plan.iter().flat_map(|plan| &plan.filter.conditions);
    let compared = frozen().filter_map(|expected| expected.condition.as_ref()).chain(filtered);
    let mut required: BTreeSet<String> = compared.map(|condition| condition.field.to_string()).collect();

    if effect.decision_fields.is_empty() {
        let cases = frozen().flat_map(|expected| &expected.cases);
        required.extend(cases.flat_map(|case| case.fields.keys().cloned()));
    }
    required.extend(effect.decision_fields);

    if required.is_empty() || !required.iter().all(|field| evidence.fields.contains_key(field)) {
        required = evidence.fields.keys().cloned().collect();
    }

    Ok(Scenario {
        exact: effect.exact || frozen().any(Expectations::exact),
        decision_fields: required.into_iter().collect(),
        tool: None,
        fields: evidence.fields.clone(),
        observation: None,
        outputs,
    })
}

pub fn simplify(incident: &Incident) -> Option<Incident> {
    let expected = incident.expectations.as_ref()?;
    let condition = expected.condition.as_ref()?;
    let plan = incident.plan.as_ref()?;
    let graph = plan.graph.as_ref()?;
    let (agent, output, label) = find_single_decision(graph)?;

    let same_source = plan.event_type == expected.source.event_type;
    let labelled = |case: &Scenario| case.outputs.is_empty() || case.outputs == [label.clone()];
    if !same_source || plan.filter.conditions != [condition.clone()] || !expected.cases.iter().all(labelled) {
        return None;
    }

    let mut cases = expected.cases.clone();

    for example in &agent.examples {
        let fields: Fields = serde_json::from_str(&example.input).ok()?;
        let matches = triggers::accepts(&plan.filter, &trigger_fields(&fields));

        if !fields.contains_key(condition.field.as_str())
            || fields.len() > MAX_FIELDS
            || matches != (example.expected == label)
        {
            return None;
        }

        let sample = Scenario {
            exact: expected.exact(),
            decision_fields: Vec::new(),
            tool: None,
            fields,
            observation: None,
            outputs: matches.then(|| label.clone()).into_iter().collect(),
        };
        if !cases.contains(&sample) {
            cases.push(sample);
        }
    }

    let trigger = TriggerStep { text: Some(label), ..graph.trigger().clone() };
    let output = OutputStep { connection: Connection::to(trigger.id.clone()), ..output.clone() };
    let direct =
        WorkflowGraph::new(vec![WorkflowStep::Trigger(trigger), WorkflowStep::Output(output)]).ok()?;

    Some(Incident {
        plan: Some(Automation { graph: Some(direct.clone()), ..plan.clone() }),
        candidate: Some(direct),
        expectations: Some(Expectations { cases, ..expected.clone() }),
        ..incident.clone()
    })
}

fn find_single_decision(graph: &WorkflowGraph) -> Option<(&AgentStep, &OutputStep, SubscriptionInstruction)> {
    let agent = graph.decisions().next()?;
    let output = graph.outputs().next()?;
    let gate = output.connection.input_conditions.get(&agent.id)?;
    let Some(Operand::Text(label)) = &gate.value else {
        return None;
    };

    let single = graph.steps().len() == DIRECT_STEPS && output.delivery != OutputDelivery::Origin;
    let compares_text =
        gate.operator == ConditionOperator::Equals && gate.field.as_deref() == Some(TEXT_FIELD);
    let label = label.parse().ok()?;
    (single && compares_text).then_some((agent, output, label))
}
