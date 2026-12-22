from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.events import EventSink
from tanuki.plugins.automation.workflows import queries
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError
from tanuki.plugins.automation.workflows.models import WorkflowRevision
from tanuki.plugins.automation.workflows.schema import WorkflowCreate, WorkflowSave
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotTurnRequested
from tanuki.schema.subscription import SubscriptionOrigin


async def record(
    *,
    db: AsyncSession,
    sink: EventSink,
    workflow_id: UUID,
    bot_id: UUID,
    user_id: UUID,
    plan: WorkflowCreate,
    origin: SubscriptionOrigin,
    cause: Event | None,
) -> WorkflowRevision:
    prior = await queries.find_revision(db=db, workflow_id=plan.replaces) if plan.replaces else None
    if isinstance(plan, WorkflowSave) and plan.revision_id and (not prior or prior.id != plan.revision_id):
        raise InvalidWorkflowError(detail="This workflow changed. Reload it before saving.")
    if prior and (prior.user_id != user_id or prior.bot_id != bot_id):
        prior = None
    messages = list(prior.requests) if prior else []
    visibility = prior.visibility if prior else None
    if (
        isinstance(cause, BotTurnRequested)
        and cause.initiator_user_id == user_id
        and not cause.background
        and visibility in (None, cause.memory_actor_id)
    ):
        visibility = cause.memory_actor_id
        identifiers = await queries.list_request_events(db=db, request=cause, user_id=user_id)
        for identifier in reversed(identifiers or [cause.id]):
            turn = cause if identifier == cause.id else await sink.store.get_event(db=db, event_id=identifier)
            if isinstance(turn, BotTurnRequested) and not turn.background:
                source = await sink.store.get_event(db=db, event_id=turn.origin_event_id)
                text = getattr(source, "text", None)
                if isinstance(text, str) and text.strip() and text not in messages:
                    messages.append(text)
    delegated = origin == SubscriptionOrigin.BOT and bool(messages) and (not prior or prior.delegated)
    if (
        isinstance(plan, WorkflowSave)
        and origin == SubscriptionOrigin.USER
        and plan.maintenance == "automatic"
    ):
        goal = (plan.maintenance_goal or "").strip()
        if not goal:
            raise InvalidWorkflowError(detail="Describe what the bot should maintain.")
        if goal != "\n".join(messages).strip():
            messages = [goal]
            visibility = None
        delegated = True

    revision = WorkflowRevision(
        workflow_id=workflow_id,
        family_id=prior.family_id if prior else workflow_id,
        bot_id=bot_id,
        user_id=user_id,
        visibility=visibility,
        requests=messages,
        plan=plan.model_dump_json(),
        delegated=delegated,
    )
    await queries.create_revision(db=db, revision=revision)
    return revision
