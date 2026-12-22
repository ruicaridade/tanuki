from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import (
    Numeric,
    RowMapping,
    String,
    and_,
    cast,
    delete,
    distinct,
    func,
    or_,
    select,
    tuple_,
)
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import aliased

from tanuki.models.event import EventRecord
from tanuki.plugins.automation.maintenance.events import (
    RECOVERY_EVENTS,
    ApprovalRequired,
    AuditCompleted,
    AuditRequested,
    ExpectationsRequested,
    FailureDetected,
    MaintenanceChecked,
    OutageUpdated,
    ProbeRequested,
    RepairApplied,
    RepairExhausted,
    RepairRequested,
    RepairVerified,
    ReviewExpired,
    RunInspected,
    ScenarioRequested,
    VerificationInconclusive,
    VerificationRequested,
    WorkflowActivated,
)
from tanuki.plugins.automation.maintenance.models import WorkflowRecovery
from tanuki.plugins.automation.workflows.events import NotificationDelivered
from tanuki.plugins.automation.workflows.models import WorkflowRevision
from tanuki.schema.events.bot import (
    BotTurnCompleted,
    BotTurnFailed,
    BotTurnRequested,
    BotTurnSkipped,
    TurnSkipReason,
)


async def list_run_markers(db: AsyncSession, keys: list[str]) -> set[str]:
    return set(await db.scalars(select(EventRecord.key).where(EventRecord.key.in_(keys))))


async def exists_completed_turn(db: AsyncSession, run_id: UUID, subscription_id: UUID) -> bool:
    result = aliased(EventRecord)
    statement = (
        select(EventRecord.id)
        .join(result, result.causation_id == EventRecord.id)
        .where(
            EventRecord.causation_id == run_id,
            EventRecord.type == BotTurnRequested.type,
            EventRecord.payload["subscription_id"].astext == str(subscription_id),
            result.type == BotTurnCompleted.type,
        )
    )
    return (await db.scalar(select(statement.exists()))) is True


async def exists_answered_turn(db: AsyncSession, request_id: UUID) -> bool:
    statement = select(EventRecord.id).where(
        EventRecord.causation_id == request_id,
        EventRecord.type == BotTurnSkipped.type,
        EventRecord.payload["reason"].astext == TurnSkipReason.ANSWERED,
    )
    return (await db.scalar(select(statement.exists()))) is True


async def exists_verified_revision(db: AsyncSession, revision_id: UUID) -> bool:
    query = select(EventRecord.id).where(
        EventRecord.type.in_((WorkflowActivated.type, MaintenanceChecked.type, RepairApplied.type)),
        EventRecord.payload["incident"]["revision_id"].astext == str(revision_id),
    )
    return bool(await db.scalar(select(query.exists())))


async def find_outage(db: AsyncSession, identifier: UUID) -> UUID | None:
    return await db.scalar(
        select(EventRecord.id)
        .where(EventRecord.type == OutageUpdated.type, EventRecord.correlation_id == identifier)
        .order_by(EventRecord.id.desc())
        .limit(1)
    )


async def find_recovery(db: AsyncSession, workflow_id: UUID) -> UUID | None:
    return await db.scalar(
        select(WorkflowRecovery.event_id).where(WorkflowRecovery.workflow_id == workflow_id)
    )


async def update_recovery(db: AsyncSession, workflow_id: UUID, event_id: UUID) -> None:
    await db.execute(
        insert(WorkflowRecovery)
        .values(workflow_id=workflow_id, event_id=event_id)
        .on_conflict_do_update(index_elements=[WorkflowRecovery.workflow_id], set_={"event_id": event_id})
    )
    await db.flush()


async def delete_recovery(db: AsyncSession, workflow_id: UUID) -> None:
    await db.execute(delete(WorkflowRecovery).where(WorkflowRecovery.workflow_id == workflow_id))
    await db.flush()


async def list_recovery_events(
    db: AsyncSession, correlation_id: UUID
) -> Sequence[tuple[UUID, str, datetime]]:
    kinds = [kind.type for kind in RECOVERY_EVENTS if kind is not ReviewExpired]
    kinds.extend((AuditRequested.type, AuditCompleted.type))
    kinds.extend((BotTurnRequested.type, BotTurnCompleted.type, BotTurnFailed.type, BotTurnSkipped.type))
    result = await db.execute(
        select(EventRecord.id, EventRecord.type, EventRecord.occurred_at)
        .where(EventRecord.correlation_id == correlation_id, EventRecord.type.in_(kinds))
        .order_by(EventRecord.id)
    )
    return result.tuples().all()


async def list_incidents(
    db: AsyncSession, family_id: UUID, kinds: list[str], limit: int = 30
) -> Sequence[UUID]:
    return (
        await db.scalars(
            select(EventRecord.id)
            .where(
                EventRecord.type.in_(kinds),
                EventRecord.payload["incident"]["family_id"].astext == str(family_id),
            )
            .order_by(EventRecord.id.desc())
            .limit(limit)
        )
    ).all()


async def list_repair_records(
    *,
    db: AsyncSession,
    bot_id: UUID,
    user_id: UUID,
    visibility: list[str],
    workflow_id: UUID | None,
    kinds: list[str],
) -> Sequence[UUID]:
    statement = (
        select(EventRecord.id)
        .join(
            WorkflowRevision,
            cast(WorkflowRevision.id, String) == EventRecord.payload["incident"]["revision_id"].astext,
        )
        .where(
            WorkflowRevision.bot_id == bot_id,
            WorkflowRevision.user_id == user_id,
            WorkflowRevision.visibility.in_(visibility),
            EventRecord.type.in_(kinds),
        )
    )
    if workflow_id:
        statement = statement.where(
            WorkflowRevision.family_id.in_(
                select(WorkflowRevision.family_id).where(
                    WorkflowRevision.workflow_id == workflow_id,
                    WorkflowRevision.bot_id == bot_id,
                    WorkflowRevision.user_id == user_id,
                )
            )
        )
    return (await db.scalars(statement.order_by(EventRecord.id.desc()).limit(20))).all()


async def list_audit_costs(db: AsyncSession, bot_id: UUID, since: datetime) -> Sequence[str | None]:
    completed = aliased(EventRecord)
    return (
        await db.scalars(
            select(cast(completed.payload["usage"]["cost_usd"].astext, String()))
            .select_from(EventRecord)
            .outerjoin(
                completed,
                and_(
                    completed.type.in_((BotTurnCompleted.type, BotTurnFailed.type)),
                    completed.payload["origin_event_id"].astext == cast(EventRecord.id, String()),
                    completed.occurred_at >= since,
                ),
            )
            .where(
                EventRecord.type == AuditRequested.type,
                EventRecord.occurred_at >= since,
                EventRecord.payload["incident"]["bot_id"].astext == str(bot_id),
            )
        )
    ).all()


async def list_workflow_families(
    db: AsyncSession, user_id: UUID, workflow_ids: list[UUID]
) -> Sequence[tuple[UUID, UUID]]:
    rows = await db.execute(
        select(WorkflowRevision.workflow_id, WorkflowRevision.family_id)
        .where(WorkflowRevision.user_id == user_id, WorkflowRevision.workflow_id.in_(workflow_ids))
        .order_by(WorkflowRevision.id)
    )
    return rows.tuples().all()


async def list_health_counts(
    db: AsyncSession, user_id: UUID, families: list[str], since: datetime
) -> Sequence[RowMapping]:
    record = EventRecord
    report = aliased(EventRecord)
    confirmed = aliased(EventRecord)
    incident = record.payload["incident"]
    family = func.coalesce(
        incident["family_id"].astext, incident["workflow_id"].astext, record.payload["family_id"].astext
    )
    owner = func.coalesce(incident["user_id"].astext, record.payload["user_id"].astext)
    occurrence = func.coalesce(incident["occurrence"].astext, record.payload["occurrence"].astext)
    workflow = func.coalesce(incident["workflow_id"].astext, record.payload["workflow_id"].astext)
    applied = record.type == RepairApplied.type
    checked = record.type.in_((RunInspected.type, FailureDetected.type))
    audit = report.type == AuditCompleted.type
    rows = await db.execute(
        select(
            family.label("family"),
            func.max(record.occurred_at).label("last_activity"),
            func.count(distinct(tuple_(workflow, occurrence))).filter(checked).label("runs"),
            func.count().filter(record.type == FailureDetected.type).label("failures"),
            func.count().filter(record.type == RepairRequested.type).label("attempts"),
            func.count().filter(applied).label("applied"),
            func.count().filter(applied, incident["approval"].astext.is_not(None)).label("approved"),
            func.count().filter(applied, confirmed.id.is_not(None)).label("verified"),
            func.count().filter(report.type == NotificationDelivered.type).label("notices"),
            func.count().filter(audit).label("audits"),
            func.count().filter(audit, report.payload["outcome"].astext == "matched").label("matches"),
            func.count().filter(audit, report.payload["outcome"].astext == "mismatch").label("mismatches"),
        )
        .select_from(record)
        .outerjoin(
            report,
            and_(
                report.causation_id == record.id,
                or_(
                    audit,
                    and_(
                        report.type == NotificationDelivered.type, report.payload["watchdog"].astext == "true"
                    ),
                ),
            ),
        )
        .outerjoin(
            confirmed,
            and_(
                applied,
                confirmed.type == RepairVerified.type,
                confirmed.correlation_id == record.correlation_id,
                confirmed.payload["incident"]["revision_id"].astext == incident["revision_id"].astext,
            ),
        )
        .where(
            record.type.in_(
                (
                    RunInspected.type,
                    FailureDetected.type,
                    RepairRequested.type,
                    RepairApplied.type,
                    AuditRequested.type,
                    ApprovalRequired.type,
                    RepairExhausted.type,
                    VerificationInconclusive.type,
                    VerificationRequested.type,
                    WorkflowActivated.type,
                    MaintenanceChecked.type,
                    RepairVerified.type,
                )
            ),
            owner == str(user_id),
            family.in_(families),
            record.occurred_at >= since,
        )
        .group_by(family)
        .order_by(func.max(record.occurred_at).desc())
    )
    return rows.mappings().all()


async def list_health_costs(
    db: AsyncSession, user_id: UUID, families: list[str], since: datetime
) -> Sequence[RowMapping]:
    result = aliased(EventRecord)
    incident = EventRecord.payload["incident"]
    family = func.coalesce(incident["family_id"].astext, incident["workflow_id"].astext)
    audit = EventRecord.type == AuditRequested.type
    verification = and_(incident["initial"].astext == "true", incident["attempt"].astext == "0")
    cost = cast(result.payload["usage"]["cost_usd"].astext, Numeric())
    rows = await db.execute(
        select(
            family.label("family"),
            func.coalesce(func.sum(cost).filter(audit), 0).label("audit_cost"),
            func.coalesce(func.sum(cost).filter(~audit, verification), 0).label("verification_cost"),
            func.coalesce(func.sum(cost).filter(~audit, ~verification), 0).label("repair_cost"),
            func.count().filter(cost.is_(None)).label("unpriced"),
        )
        .select_from(EventRecord)
        .join(
            result,
            and_(
                result.type.in_((BotTurnCompleted.type, BotTurnFailed.type)),
                result.payload["origin_event_id"].astext == cast(EventRecord.id, String()),
                result.occurred_at >= since,
            ),
        )
        .where(
            EventRecord.type.in_(
                (
                    AuditRequested.type,
                    ExpectationsRequested.type,
                    ProbeRequested.type,
                    ScenarioRequested.type,
                    RepairRequested.type,
                )
            ),
            EventRecord.occurred_at >= since,
            incident["user_id"].astext == str(user_id),
            family.in_(families),
        )
        .group_by(family)
    )
    return rows.mappings().all()
