from tanuki.plugins.automation.maintenance import verification
from tanuki.plugins.automation.maintenance.events import Incident, RepairProposal
from tanuki.plugins.automation.workflows.schema import Automation


def revised(incident: Incident, proposal: RepairProposal | None) -> Incident | None:
    plan, base = incident.plan, incident.base
    if not plan or not base or not proposal or proposal.await_next_run:
        return None

    try:
        candidate = _candidate(plan=plan, proposal=proposal)
        if candidate is None or candidate in (plan, base) or not _preserves(base=base, candidate=candidate):
            return None
        approval = verification.approval(base=base, plan=candidate)
    except ValueError:
        return None

    return incident.model_copy(
        update={
            "plan": candidate,
            "candidate": candidate.graph,
            "approval": approval,
            "observed": (),
            "accepted": (),
        }
    )


def _candidate(plan: Automation, proposal: RepairProposal) -> Automation | None:
    if sum(value is not None for value in (proposal.plan, proposal.patch, proposal.instruction)) != 1:
        return None

    if proposal.plan is not None:
        return proposal.plan

    if proposal.patch is not None:
        return proposal.patch.apply(plan=plan)

    if not plan.graph:
        return plan.model_copy(update={"instruction": proposal.instruction})

    if not any(step.id == proposal.step_id for step in plan.graph.agents):
        return None

    steps = tuple(
        step.model_copy(update={"instruction": proposal.instruction}) if step.id == proposal.step_id else step
        for step in plan.graph.steps
    )
    return plan.model_copy(update={"graph": plan.graph.model_copy(update={"steps": steps})})


def _preserves(base: Automation, candidate: Automation) -> bool:
    if candidate.graph and candidate.instruction is not None:
        return False

    if not base.graph or not base.graph.decisions:
        return True

    kept = [step.examples for step in candidate.graph.decisions] if candidate.graph else []
    return all(step.examples in kept for step in base.graph.decisions)
