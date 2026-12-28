use std::collections::BTreeMap;

use tanuki::schema::subscription::SubscriptionFilter;
use tanuki::schema::validate;
use tanuki::schema::workflow::StepId;
use tanuki_workflows::schema::{Automation, Connection, TriggerStep, WorkflowGraph, WorkflowStep};

use crate::events::Incident;
use crate::schema::{AutomationPatch, RepairProposal, RepairStepPatch};
use crate::verification;

pub fn revise(incident: &Incident, proposal: &RepairProposal) -> Option<Incident> {
    if proposal.await_next_run {
        return None;
    }

    let (plan, base) = (incident.plan.as_ref()?, incident.base.as_ref()?);
    let candidate = find_candidate(plan, proposal)?;
    validate(&candidate).ok()?;

    if candidate == *plan || candidate == *base || !preserves(base, &candidate) {
        return None;
    }

    let approval = verification::find_approval(base, &candidate).ok()?;

    Some(Incident {
        candidate: candidate.graph.clone(),
        plan: Some(candidate),
        approval: approval.map(str::to_owned),
        observed: Vec::new(),
        accepted: Vec::new(),
        ..incident.clone()
    })
}

fn find_candidate(plan: &Automation, proposal: &RepairProposal) -> Option<Automation> {
    match (&proposal.plan, &proposal.patch, &proposal.instruction) {
        (Some(plan), None, None) => Some(plan.clone()),
        (None, Some(patch), None) => apply(patch, plan),
        (None, None, Some(instruction)) if plan.graph.is_none() => {
            Some(Automation { instruction: Some(instruction.clone()), ..plan.clone() })
        }
        (None, None, Some(instruction)) => {
            let edit = RepairStepPatch {
                id: proposal.step_id.as_ref()?.parse().ok()?,
                text: None,
                instruction: Some(instruction.clone()),
                inputs: None,
                input_conditions: None,
            };
            Some(Automation { graph: edit_graph(plan.graph.as_ref(), &[edit])?, ..plan.clone() })
        }
        _ => None,
    }
}

fn apply(patch: &AutomationPatch, plan: &Automation) -> Option<Automation> {
    Some(Automation {
        event_type: patch.event_type.as_ref().unwrap_or(&plan.event_type).clone(),
        filter: SubscriptionFilter {
            conditions: patch.conditions.as_ref().unwrap_or(&plan.filter.conditions).clone(),
            in_conversation: plan.filter.in_conversation,
        },
        graph: edit_graph(plan.graph.as_ref(), &patch.steps)?,
        instruction: patch.instruction.as_ref().or(plan.instruction.as_ref()).cloned(),
    })
}

fn edit_graph(graph: Option<&WorkflowGraph>, edits: &[RepairStepPatch]) -> Option<Option<WorkflowGraph>> {
    let mut pending: BTreeMap<&StepId, &RepairStepPatch> =
        edits.iter().map(|edit| (&edit.id, edit)).collect();
    if pending.len() != edits.len() {
        return None;
    }

    let steps =
        graph.into_iter().flat_map(|graph| graph.steps()).map(|step| match pending.remove(step.id()) {
            Some(edit) => edit_step(step, edit),
            None => Some(step.clone()),
        });
    let steps = steps.collect::<Option<Vec<_>>>()?;

    if !pending.is_empty() {
        return None;
    }

    graph.map(|_| WorkflowGraph::new(steps)).transpose().ok()
}

fn edit_step(step: &WorkflowStep, edit: &RepairStepPatch) -> Option<WorkflowStep> {
    let rewires = edit.inputs.is_some() || edit.input_conditions.is_some();
    let mut step = step.clone();

    match &mut step {
        WorkflowStep::Trigger(TriggerStep { text, .. }) if edit.instruction.is_none() && !rewires => {
            *text = edit.text.clone().or_else(|| text.take());
        }
        WorkflowStep::Agent(agent) if edit.text.is_none() => {
            agent.instruction = edit.instruction.clone().unwrap_or(agent.instruction.clone());
            rewire(&mut agent.connection, edit);
        }
        WorkflowStep::Code(code) if edit.text.is_none() && edit.instruction.is_none() => {
            rewire(&mut code.connection, edit);
        }
        WorkflowStep::Output(output) if edit.text.is_none() && edit.instruction.is_none() => {
            rewire(&mut output.connection, edit);
        }
        _ => return None,
    }

    Some(step)
}

fn rewire(connection: &mut Connection, edit: &RepairStepPatch) {
    if let Some(inputs) = &edit.inputs {
        connection.inputs.clone_from(inputs);
    }
    if let Some(conditions) = &edit.input_conditions {
        connection.input_conditions.clone_from(conditions);
    }
}

fn preserves(base: &Automation, candidate: &Automation) -> bool {
    if candidate.graph.is_some() && candidate.instruction.is_some() {
        return false;
    }

    let kept: Vec<_> = candidate.graph.iter().flat_map(|graph| graph.decisions()).collect();
    let mut original = base.graph.iter().flat_map(|graph| graph.decisions());
    original.all(|decision| kept.iter().any(|agent| agent.examples == decision.examples))
}
