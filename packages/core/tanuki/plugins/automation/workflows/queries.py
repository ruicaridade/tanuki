from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import (
    UUID as DATABASE_UUID,
)
from sqlalchemy import (
    String,
    and_,
    cast,
    delete,
    desc,
    or_,
    select,
    update,
)
from sqlalchemy.dialects.postgresql import JSONB, distinct_on, insert
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import aliased, load_only

from tanuki.models.bot import Bot
from tanuki.models.event import EventRecord
from tanuki.models.subscription import Subscription
from tanuki.plugins.automation.workflows.events import NotificationDelivered, StepCompleted, StepReady
from tanuki.plugins.automation.workflows.models import WorkflowDefinition, WorkflowRevision, WorkflowState
from tanuki.plugins.automation.workflows.schema import StateUpdate, WorkflowMetadata
from tanuki.schema.events.bot import (
    BotTurnCompleted,
    BotTurnRequested,
    BotTurnSkipped,
)
from tanuki.schema.subscription import SubscriptionDetail


async def list_workflows(
    db: AsyncSession, bot_ids: Sequence[UUID], internal_types: frozenset[str]
) -> Sequence[tuple[Subscription, WorkflowDefinition | None]]:
    result = await db.execute(
        select(Subscription, WorkflowDefinition)
        .outerjoin(WorkflowDefinition, WorkflowDefinition.subscription_id == Subscription.id)
        .where(
            Subscription.bot_id.in_(bot_ids),
            Subscription.event_type.not_in(internal_types),
        )
        .order_by(Subscription.created_at.desc(), Subscription.id.desc())
    )
    return result.tuples().all()


async def find_subscription_for_update(db: AsyncSession, subscription_id: UUID) -> Subscription | None:
    result = await db.execute(
        select(Subscription).where(Subscription.id == subscription_id).with_for_update()
    )
    return result.scalar_one_or_none()


async def list_drafts(db: AsyncSession, bot_ids: list[UUID]) -> Sequence[WorkflowDefinition]:
    statement = (
        select(WorkflowDefinition)
        .where(WorkflowDefinition.bot_id.in_(bot_ids), WorkflowDefinition.draft.is_not(None))
        .order_by(WorkflowDefinition.subscription_id.desc())
    )
    return (await db.scalars(statement)).all()


async def create_definition(
    db: AsyncSession,
    subscription: Subscription | SubscriptionDetail,
    bot_id: UUID,
    definition: WorkflowMetadata,
) -> None:
    db.add(
        WorkflowDefinition(
            subscription_id=subscription.id,
            bot_id=bot_id,
            draft=subscription if isinstance(subscription, SubscriptionDetail) else None,
            title=definition.title,
            graph=definition.graph,
            positions=definition.positions,
            destination=definition.destination,
        )
    )
    await db.flush()


async def delete_definition(db: AsyncSession, subscription_id: UUID) -> None:
    await db.execute(delete(WorkflowDefinition).where(WorkflowDefinition.subscription_id == subscription_id))
    await db.flush()


async def delete_bot_definitions(db: AsyncSession, bot_id: UUID) -> None:
    await db.execute(delete(WorkflowRevision).where(WorkflowRevision.bot_id == bot_id))
    dependent_draft = and_(
        WorkflowDefinition.draft.is_not(None),
        cast(WorkflowDefinition.graph, JSONB).contains({"steps": [{"bot_id": str(bot_id)}]}),
    )
    await db.execute(
        delete(WorkflowDefinition).where(or_(WorkflowDefinition.bot_id == bot_id, dependent_draft))
    )
    await db.flush()


async def find_definition(
    db: AsyncSession, subscription_id: UUID, *, lock: bool = False
) -> WorkflowDefinition | None:
    statement = select(WorkflowDefinition).where(WorkflowDefinition.subscription_id == subscription_id)
    if lock:
        statement = statement.with_for_update()
    return (await db.execute(statement)).scalar_one_or_none()


async def list_children(db: AsyncSession, subscription_id: UUID) -> Sequence[Subscription]:
    statement = select(Subscription).where(
        Subscription.event_type == StepReady.type,
        cast(Subscription.filter, JSONB)["conditions"][0]["value"].astext.startswith(f"{subscription_id}:"),
    )
    return (await db.execute(statement)).scalars().all()


async def list_notifications(
    db: AsyncSession, bot_ids: Sequence[str], user_id: UUID, limit: int
) -> Sequence[tuple[UUID, UUID, datetime, str | None, str]]:
    result = aliased(EventRecord)
    statement = (
        select(
            result.id,
            WorkflowDefinition.bot_id,
            result.occurred_at,
            WorkflowDefinition.destination,
            cast(result.payload["text"].astext, String()),
        )
        .select_from(EventRecord)
        .join(result, result.causation_id == EventRecord.id)
        .join(Subscription, cast(Subscription.id, String) == EventRecord.payload["subscription_id"].astext)
        .join(WorkflowDefinition, WorkflowDefinition.subscription_id == Subscription.id)
        .where(
            Subscription.created_by_user_id == user_id,
            WorkflowDefinition.destination.is_not(None),
            result.type == BotTurnCompleted.type,
            EventRecord.payload["bot_id"].astext.in_(bot_ids),
            EventRecord.type == BotTurnRequested.type,
            cast(WorkflowDefinition.bot_id, String) == EventRecord.payload["bot_id"].astext,
        )
        .order_by(result.id.desc())
        .limit(limit)
    )
    delivered = (
        select(
            EventRecord.id,
            cast(EventRecord.payload["bot_id"].astext, DATABASE_UUID),
            EventRecord.occurred_at,
            cast(EventRecord.payload["title"].astext, String()),
            cast(EventRecord.payload["text"].astext, String()),
        )
        .outerjoin(Subscription, cast(Subscription.id, String) == EventRecord.payload["workflow_id"].astext)
        .where(
            or_(Subscription.id.is_not(None), EventRecord.payload["watchdog"].astext == "true"),
            EventRecord.type == NotificationDelivered.type,
            EventRecord.payload["user_id"].astext == str(user_id),
            EventRecord.payload["bot_id"].astext.in_(bot_ids),
        )
    )
    combined = statement.union_all(delivered).order_by(desc("id")).limit(limit)
    return (await db.execute(combined)).tuples().all()


async def list_workflow_bots(db: AsyncSession, bot_ids: set[UUID]) -> Sequence[Bot]:
    result = await db.execute(select(Bot).where(Bot.id.in_(bot_ids)))
    return result.scalars().all()


async def list_dependent_subscriptions(db: AsyncSession, bot_id: UUID) -> Sequence[Subscription]:
    statement = (
        select(Subscription)
        .join(WorkflowDefinition, Subscription.id == WorkflowDefinition.subscription_id)
        .where(
            WorkflowDefinition.bot_id != bot_id,
            cast(WorkflowDefinition.graph, JSONB).contains({"steps": [{"bot_id": str(bot_id)}]}),
        )
    )
    return (await db.execute(statement)).scalars().all()


async def list_definition_ids(db: AsyncSession, bot_id: UUID) -> Sequence[UUID]:
    result = await db.execute(
        select(WorkflowDefinition.subscription_id).where(WorkflowDefinition.bot_id == bot_id)
    )
    return result.scalars().all()


async def list_started_workflows(db: AsyncSession, correlation_id: UUID) -> set[str]:
    ready = select(EventRecord.payload["workflow_id"].astext).where(
        EventRecord.correlation_id == correlation_id, EventRecord.type == StepReady.type
    )
    completed = select(EventRecord.payload["step"]["workflow_id"].astext).where(
        EventRecord.correlation_id == correlation_id,
        EventRecord.type == StepCompleted.type,
        EventRecord.payload["step"]["workflow_id"].astext.is_not(None),
    )
    return set(await db.scalars(ready.union_all(completed)))


async def find_state(db: AsyncSession, workflow_id: UUID, bot_id: UUID, name: str) -> WorkflowState | None:
    return await db.get(WorkflowState, (workflow_id, bot_id, name), populate_existing=True)


async def update_state(db: AsyncSession, workflow_id: UUID, bot_id: UUID, change: StateUpdate) -> int | None:
    if change.revision == 0:
        statement = (
            insert(WorkflowState)
            .values(workflow_id=workflow_id, bot_id=bot_id, name=change.name, value=change.value, revision=1)
            .on_conflict_do_nothing()
            .returning(WorkflowState.revision)
        )
        revision = await db.scalar(statement)
    else:
        revision = await db.scalar(
            update(WorkflowState)
            .where(
                WorkflowState.workflow_id == workflow_id,
                WorkflowState.bot_id == bot_id,
                WorkflowState.name == change.name,
                WorkflowState.revision == change.revision,
            )
            .values(value=change.value, revision=WorkflowState.revision + 1)
            .returning(WorkflowState.revision)
        )
    await db.flush()
    return revision


async def delete_state(db: AsyncSession, workflow_id: UUID) -> None:
    await db.execute(delete(WorkflowState).where(WorkflowState.workflow_id == workflow_id))
    await db.flush()


async def delete_bot_state(db: AsyncSession, bot_id: UUID) -> None:
    owned = select(WorkflowDefinition.subscription_id).where(WorkflowDefinition.bot_id == bot_id)
    await db.execute(
        delete(WorkflowState).where(or_(WorkflowState.bot_id == bot_id, WorkflowState.workflow_id.in_(owned)))
    )
    await db.flush()


async def list_latest_revisions(db: AsyncSession, workflow_ids: list[UUID]) -> Sequence[WorkflowRevision]:
    return (
        await db.scalars(
            select(WorkflowRevision)
            .options(
                load_only(
                    WorkflowRevision.workflow_id,
                    WorkflowRevision.user_id,
                    WorkflowRevision.delegated,
                    WorkflowRevision.requests,
                )
            )
            .ext(distinct_on(WorkflowRevision.workflow_id))
            .where(WorkflowRevision.workflow_id.in_(workflow_ids))
            .order_by(WorkflowRevision.workflow_id, WorkflowRevision.id.desc())
        )
    ).all()


async def find_revision(db: AsyncSession, workflow_id: UUID) -> WorkflowRevision | None:
    return await db.scalar(
        select(WorkflowRevision)
        .where(WorkflowRevision.workflow_id == workflow_id)
        .order_by(WorkflowRevision.id.desc())
        .limit(1)
    )


async def create_revision(db: AsyncSession, revision: WorkflowRevision) -> None:
    db.add(revision)
    await db.flush()


async def list_request_events(db: AsyncSession, request: BotTurnRequested, user_id: UUID) -> Sequence[UUID]:
    answered = aliased(EventRecord)
    return (
        await db.scalars(
            select(EventRecord.id)
            .where(
                EventRecord.type == BotTurnRequested.type,
                EventRecord.payload["bot_id"].astext == str(request.bot_id),
                EventRecord.payload["initiator_user_id"].astext == str(user_id),
                EventRecord.payload["conversation_key"].astext == request.conversation_key,
                EventRecord.payload["memory_actor_id"].astext == request.memory_actor_id,
                or_(
                    EventRecord.id <= request.id,
                    select(answered.id)
                    .where(
                        answered.type == BotTurnSkipped.type,
                        answered.causation_id == EventRecord.id,
                        answered.payload["answered_by"].astext == str(request.origin_event_id),
                    )
                    .exists(),
                ),
            )
            .order_by(EventRecord.id.desc())
            .limit(20)
        )
    ).all()


async def update_revision_state(db: AsyncSession, previous: UUID, replacement: UUID) -> None:
    await db.execute(
        update(WorkflowState).where(WorkflowState.workflow_id == previous).values(workflow_id=replacement)
    )
    await db.flush()


async def list_readable_revisions(
    *, db: AsyncSession, bot_id: UUID, user_id: UUID, visibility: Sequence[str], workflow_id: UUID | None
) -> Sequence[UUID]:
    owned = and_(WorkflowRevision.bot_id == bot_id, WorkflowRevision.user_id == user_id)
    statement = select(WorkflowRevision.id).where(owned, WorkflowRevision.visibility.in_(visibility))
    if workflow_id is not None:
        families = select(WorkflowRevision.family_id).where(
            owned, WorkflowRevision.workflow_id == workflow_id
        )
        statement = statement.where(WorkflowRevision.family_id.in_(families))
    return (await db.scalars(statement)).all()


async def list_workflow_families(
    db: AsyncSession, user_id: UUID, workflow_ids: Sequence[UUID]
) -> Sequence[tuple[UUID, UUID]]:
    rows = await db.execute(
        select(WorkflowRevision.workflow_id, WorkflowRevision.family_id)
        .where(WorkflowRevision.user_id == user_id, WorkflowRevision.workflow_id.in_(workflow_ids))
        .order_by(WorkflowRevision.id)
    )
    return rows.tuples().all()


async def list_event_keys(db: AsyncSession, keys: Sequence[str]) -> set[str]:
    return {key for key in await db.scalars(select(EventRecord.key).where(EventRecord.key.in_(keys))) if key}


async def list_revisions(
    db: AsyncSession, family_id: UUID, bot_id: UUID, user_id: UUID
) -> Sequence[WorkflowRevision]:
    return (
        await db.scalars(
            select(WorkflowRevision)
            .where(
                WorkflowRevision.family_id == family_id,
                WorkflowRevision.bot_id == bot_id,
                WorkflowRevision.user_id == user_id,
            )
            .order_by(WorkflowRevision.id.desc())
            .limit(30)
        )
    ).all()
