use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde_json::Value;
use tanuki::schema::workflow::{StepId, WorkflowInput, WorkflowResult};

use crate::schema::{
    ConditionOperator, ConnectionCondition, Operand, TEXT_FIELD, WorkflowGraph, WorkflowStep,
};

pub fn inputs(
    graph: &WorkflowGraph,
    step: &WorkflowStep,
    results: &BTreeMap<StepId, WorkflowResult>,
) -> Vec<WorkflowInput> {
    let reached = step.inputs().iter().filter_map(|source| Some((source, results.get(source)?)));
    let passing = reached.filter(|(source, result)| {
        step.condition(source).is_none_or(|condition| matches(graph, source, condition, result))
    });

    passing
        .map(|(source, result)| WorkflowInput { step_id: source.clone(), result: result.clone() })
        .collect()
}

pub fn matches(
    graph: &WorkflowGraph,
    source: &StepId,
    condition: &ConnectionCondition,
    result: &WorkflowResult,
) -> bool {
    if condition.operator != ConditionOperator::Otherwise {
        return holds(condition, result);
    }

    let mut siblings = graph.children(source).filter_map(|child| child.condition(source));
    !siblings.any(|sibling| sibling.operator != ConditionOperator::Otherwise && holds(sibling, result))
}

fn holds(condition: &ConnectionCondition, result: &WorkflowResult) -> bool {
    let Some(field) = &condition.field else {
        return false;
    };
    let actual = read(result, field);

    match (condition.operator, &actual, &condition.value) {
        (ConditionOperator::Missing, actual, _) => actual.is_null(),
        (ConditionOperator::Exists, actual, _) => !actual.is_null(),
        (ConditionOperator::NotEquals, Value::Bool(actual), Some(Operand::Flag(expected))) => {
            actual != expected
        }
        (_, Value::Bool(actual), Some(Operand::Flag(expected))) => actual == expected,
        (operator, Value::Number(actual), Some(Operand::Integer(expected))) => {
            let ordering = match actual.as_i128() {
                Some(actual) => Some(actual.cmp(&i128::from(*expected))),
                None => actual.as_f64().partial_cmp(&Some(*expected as f64)),
            };
            is_ordered(operator, ordering)
        }
        (operator, Value::Number(actual), Some(Operand::Decimal(expected))) => {
            is_ordered(operator, actual.as_f64().partial_cmp(&Some(*expected)))
        }
        (operator, Value::String(actual), Some(Operand::Text(expected))) => {
            compare_texts(operator, actual, expected)
        }
        _ => false,
    }
}

fn read(result: &WorkflowResult, field: &str) -> Value {
    if field == TEXT_FIELD {
        return result.text.as_str().into();
    }

    let found = field.split('.').skip(1).try_fold(&result.data, |value, part| match value {
        Value::Object(fields) => fields.get(part),
        Value::Array(items) => items.get(part.parse::<usize>().ok()?),
        _ => None,
    });
    found.cloned().unwrap_or_default()
}

fn is_ordered(operator: ConditionOperator, ordering: Option<Ordering>) -> bool {
    match operator {
        ConditionOperator::GreaterThan => ordering == Some(Ordering::Greater),
        ConditionOperator::LessThan => ordering == Some(Ordering::Less),
        ConditionOperator::AtLeast => ordering.is_some_and(Ordering::is_ge),
        ConditionOperator::AtMost => ordering.is_some_and(Ordering::is_le),
        ConditionOperator::Equals => ordering == Some(Ordering::Equal),
        _ => ordering != Some(Ordering::Equal),
    }
}

fn compare_texts(operator: ConditionOperator, actual: &str, expected: &str) -> bool {
    match operator {
        ConditionOperator::Contains => actual.contains(expected),
        ConditionOperator::StartsWith => actual.starts_with(expected),
        ConditionOperator::Equals => actual == expected,
        _ => actual != expected,
    }
}
