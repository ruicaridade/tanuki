from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.events import EventStore
from tanuki.lib.engine.hooks import HookContext
from tanuki.plugins.automation.workflows import queries, routing
from tanuki.plugins.automation.workflows.events import (
    BlockReason,
    StepBlocked,
    StepCompleted,
    StepReady,
    StepSkipped,
)
from tanuki.plugins.automation.workflows.schema import ConnectedStep, WorkflowGraph
from tanuki.schema.events.bot import BotTurnCompleted
from tanuki.schema.workflow import WorkflowInput, WorkflowInvocation, WorkflowResult, WorkflowStepRun

MAX_INPUT_BYTES = 1_048_576


async def complete(
    context: HookContext, step: WorkflowStepRun, bot_id: UUID, result: WorkflowResult | None = None
) -> None:
    await context.events.emit(
        event=StepCompleted(
            key=step.key(event_type=StepCompleted.type),
            step=step,
            bot_id=bot_id,
            result_id=context.event.id,
            result=result,
        )
    )


async def block(context: HookContext, step: WorkflowStepRun, bot_id: UUID, reason: BlockReason) -> None:
    await context.events.emit(
        event=StepBlocked(
            key=step.key(event_type=StepBlocked.type),
            bot_id=bot_id,
            workflow_id=step.workflow_id,
            run_id=step.run_id,
            step_id=step.step_id,
            reason=reason,
        )
    )


async def dependencies(
    context: HookContext, step: WorkflowStepRun, graph: WorkflowGraph, target: ConnectedStep
) -> tuple[UUID | None, ...] | None:
    identifiers: list[UUID | None] = []
    for source in target.inputs:
        parent = WorkflowStepRun(workflow_id=step.workflow_id, run_id=step.run_id, step_id=source)
        marker = await context.store.find_event(db=context.db, key=parent.key(event_type=StepCompleted.type))
        if not isinstance(marker, StepCompleted):
            skipped = await context.store.find_event(
                db=context.db, key=parent.key(event_type=StepSkipped.type)
            )
            if not isinstance(skipped, StepSkipped):
                return None
            identifiers.append(None)
            continue

        identifier = marker.id if marker.step else marker.result_id
        condition = target.input_conditions.get(source)
        if condition is not None:
            result = marker.result or await _result(
                store=context.store, db=context.db, identifier=marker.result_id, parent=parent
            )
            if result is None:
                return None
            if not routing.matches(graph=graph, source=source, condition=condition, result=result):
                identifiers.append(None)
                continue
        identifiers.append(identifier)
    return tuple(identifiers)


async def _result(
    store: EventStore, db: AsyncSession, identifier: UUID, parent: WorkflowStepRun
) -> WorkflowResult | None:
    event = await store.get_event(db=db, event_id=identifier)
    if isinstance(event, StepCompleted):
        if event.step != parent:
            return None
        if event.result is not None:
            return event.result
        event = await store.get_event(db=db, event_id=event.result_id)
    return WorkflowResult(text=event.text) if isinstance(event, BotTurnCompleted) else None


async def resolve(
    store: EventStore,
    db: AsyncSession,
    step: WorkflowStepRun,
    result_ids: tuple[UUID | None, ...],
    inputs: tuple[str, ...],
) -> WorkflowInvocation | None:
    if len(result_ids) != len(inputs) or not any(result_ids):
        return None
    values: list[WorkflowInput] = []
    size = 0
    for source, identifier in zip(inputs, result_ids, strict=True):
        if identifier is None:
            continue
        parent = WorkflowStepRun(workflow_id=step.workflow_id, run_id=step.run_id, step_id=source)
        result = await _result(store=store, db=db, identifier=identifier, parent=parent)
        if result is None:
            return None
        value = WorkflowInput(step_id=source, result=result)
        size += len(value.model_dump_json().encode())
        if size > MAX_INPUT_BYTES:
            return None
        values.append(value)
    return WorkflowInvocation(step=step, inputs=tuple(values))


async def for_agent(store: EventStore, db: AsyncSession, event: StepReady) -> WorkflowInvocation | None:
    definition = await queries.find_definition(db=db, subscription_id=event.workflow_id)
    if not definition or not definition.graph:
        return None
    agent = next((agent for agent in definition.graph.agents if agent.id == event.step_id), None)
    if not agent or agent.bot_id != event.bot_id:
        return None
    return await resolve(
        store=store,
        db=db,
        step=WorkflowStepRun(workflow_id=event.workflow_id, run_id=event.run_id, step_id=event.step_id),
        result_ids=event.result_ids,
        inputs=agent.inputs,
    )
