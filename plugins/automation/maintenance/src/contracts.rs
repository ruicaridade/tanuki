use serde_json::{Value, json};
use tanuki::prelude::*;
use tanuki::schema::subscription::{ConditionValue, SubscriptionCondition, SubscriptionOperator};
use tanuki::tool::ToolSpec;
use tanuki_schedules::events::ScheduleTriggered;
use tanuki_workflows::schema::WorkflowAuthoringDetail;
use tanuki_workflows::triggers::{self, FieldKind, FieldType};

use crate::errors::AnswerError;
use crate::events::Consultation;
use crate::schema::{AcceptanceCases, AcceptanceField, AcceptanceInput, AcceptanceRule, FieldValue};

pub fn catalogue(registry: &PluginRegistry, options: &WorkflowAuthoringDetail, intent: &str) -> Consultation {
    let mut lines = vec!["Event types and fields (? means nullable):".to_owned()];
    let triggers = &options.capabilities.triggers;

    for trigger in triggers {
        let Some(kind) = registry.kind(&trigger.event_type) else {
            continue;
        };
        let fields = trigger.fields.iter().map(|field| format!("{field}:{}", describe(kind, field)));
        lines.push(format!("{} {}", trigger.event_type, fields.collect::<Vec<_>>().join(",")));
    }

    let mentioned = list_mentioned(registry, options, intent);
    lines.extend(mentioned.iter().map(|tool| {
        let contract = json!({ "input": tool.input_schema, "result": (tool.output_schema)() });
        format!("Tool {} {contract}", tool.name)
    }));

    Consultation {
        catalogue: lines.join("\n"),
        tool_names: mentioned.iter().map(|tool| tool.name.to_owned()).collect(),
        event_fields: triggers
            .iter()
            .map(|trigger| (trigger.event_type.clone(), trigger.fields.clone()))
            .collect(),
        ..Consultation::default()
    }
}

fn describe(kind: &Kind, field: &str) -> String {
    triggers::field_type(kind, field).map_or_else(|| "unknown".to_owned(), |found| found.to_string())
}

fn list_mentioned(
    registry: &PluginRegistry,
    options: &WorkflowAuthoringDetail,
    intent: &str,
) -> Vec<&'static ToolSpec> {
    let intent = intent.to_lowercase();
    let words: Vec<&str> = intent
        .split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_')
        .filter(|word| !word.is_empty())
        .collect();
    let phrase = format!(" {} ", words.join(" "));
    let mentions = |name: &str| {
        words.contains(&name)
            || (name.contains('_') && phrase.contains(&format!(" {} ", name.replace('_', " "))))
    };
    let available = registry.plugins().iter().filter(|plugin| {
        registry.integration(plugin.name()).is_none()
            || options.connected_plugins.iter().any(|connected| connected == plugin.name())
    });

    available
        .flat_map(|plugin| {
            let whole = mentions(plugin.name());
            let words = &words;
            simulated(plugin).filter(move |tool| whole || words.contains(&tool.name))
        })
        .collect()
}

fn simulated(plugin: &Arc<dyn Plugin>) -> impl Iterator<Item = &'static ToolSpec> + use<> {
    plugin.simulation_tools().into_iter().flatten().filter(|tool| !tool.external_write)
}

pub fn check(
    registry: &PluginRegistry,
    spec: &AcceptanceCases,
    consultation: &Consultation,
) -> Result<(), AnswerError> {
    let event_type = spec.source.event_type.as_str();
    let offered = &consultation.event_fields;
    let known = registry.kind(event_type).filter(|_| offered.is_empty() || offered.contains_key(event_type));
    let Some(kind) = known else {
        return Err(AnswerError::because("Unknown event type."));
    };
    let names = offered.get(event_type).cloned().unwrap_or_else(|| kind.fields());

    if let Some(condition) = &spec.condition {
        check_condition(kind, &names, condition)?;
    }

    let timed = event_type == ScheduleTriggered::NAME && spec.rule == AcceptanceRule::Conditional;
    if timed && !consultation.tool_names.is_empty() && spec.cases.iter().any(|case| case.tool.is_none()) {
        return Err(AnswerError::because(
            "Use the available tool result schema for conditional tool checks.",
        ));
    }

    for case in &spec.cases {
        for field in &case.fields {
            check_field(kind, &names, field)?;
        }

        check_observation(registry, case, &consultation.tool_names)?;
    }

    Ok(())
}

fn check_condition(
    kind: &Kind,
    names: &[String],
    condition: &SubscriptionCondition,
) -> Result<(), AnswerError> {
    let field = condition.field.as_str();
    let boolean = triggers::field_type(kind, field).is_some_and(|found| found.kind == FieldKind::Boolean);
    let compares_flag = matches!(condition.value, Some(ConditionValue::Flag(_)));
    let partial = condition.operator == SubscriptionOperator::Contains;

    if !names.iter().any(|name| name == field) || boolean != compares_flag || (boolean && partial) {
        return Err(AnswerError::because("Invalid event comparison type."));
    }

    Ok(())
}

fn check_field(kind: &Kind, names: &[String], field: &AcceptanceField) -> Result<(), AnswerError> {
    if !names.contains(&field.name) {
        return Err(AnswerError::because("Unknown event field."));
    }

    let Some(FieldType { kind, nullable }) = triggers::field_type(kind, &field.name) else {
        return Ok(());
    };
    let fits = match &field.value {
        None => nullable,
        Some(FieldValue::Flag(_)) => kind == FieldKind::Boolean,
        Some(FieldValue::Integer(_)) => kind == FieldKind::Integer,
        Some(FieldValue::Text(_)) => kind == FieldKind::Text,
    };

    if !fits {
        return Err(AnswerError::because(format!("Wrong event value type for {}.", field.name)));
    }

    Ok(())
}

fn check_observation(
    registry: &PluginRegistry,
    case: &AcceptanceInput,
    tool_names: &[String],
) -> Result<(), AnswerError> {
    if case.tool.is_none() && (tool_names.is_empty() || case.observation.is_none()) {
        return Ok(());
    }

    let (Some(name), Some(observation)) = (&case.tool, &case.observation) else {
        return Err(AnswerError::because("Missing tool name or result."));
    };
    if !tool_names.contains(name) {
        return Err(AnswerError::because("Missing tool name or result."));
    }

    let tool = registry.plugins().iter().flat_map(simulated).find(|tool| tool.name == name);
    let contract = tool.and_then(|tool| jsonschema::validator_for(&(tool.output_schema)()).ok());
    let contract = contract.ok_or_else(|| AnswerError::because("Tool contract unavailable."))?;
    let observation: Value = serde_json::from_str(observation).map_err(|_| AnswerError::Unreadable)?;

    if !contract.is_valid(&observation) {
        return Err(AnswerError::Unreadable);
    }

    Ok(())
}
