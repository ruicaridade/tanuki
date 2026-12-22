from collections.abc import Sequence
from datetime import datetime
from decimal import Decimal
from uuid import UUID

from sqlalchemy import delete, func, select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.control import BotControl, RequestCharge, ToolApproval
from tanuki.schema.control import ControlUpdate


async def find_control(db: AsyncSession, bot_id: UUID, lock: bool = False) -> BotControl | None:
    statement = (
        select(BotControl).where(BotControl.bot_id == bot_id).execution_options(populate_existing=True)
    )
    if lock:
        statement = statement.with_for_update()
    return await db.scalar(statement)


async def get_control_for_update(db: AsyncSession, bot_id: UUID) -> BotControl:
    statement = insert(BotControl).values(bot_id=bot_id, paused=False, approval_tools=[], denied_tools=[])
    await db.execute(statement.on_conflict_do_nothing(index_elements=[BotControl.bot_id]))
    result = await db.execute(
        select(BotControl)
        .where(BotControl.bot_id == bot_id)
        .with_for_update()
        .execution_options(populate_existing=True)
    )
    return result.scalar_one()


async def update_control(db: AsyncSession, bot_id: UUID, policy: ControlUpdate) -> None:
    values = policy.model_dump()
    values["tool_grants"] = [grant.model_dump(mode="json") for grant in policy.tool_grants]
    statement = insert(BotControl).values(bot_id=bot_id, **values)
    await db.execute(statement.on_conflict_do_update(index_elements=[BotControl.bot_id], set_=values))
    await db.flush()


async def get_usage(db: AsyncSession, bot_id: UUID, since: datetime) -> tuple[int, Decimal]:
    statement = select(
        func.count(),
        func.coalesce(
            func.sum(func.coalesce(RequestCharge.cost_usd, RequestCharge.reserved_usd)), Decimal(0)
        ),
    ).where(RequestCharge.bot_id == bot_id, RequestCharge.created_at >= since)
    total, cost = (await db.execute(statement)).one()
    return total, cost


async def create_charge(db: AsyncSession, bot_id: UUID, now: datetime, estimate: Decimal) -> RequestCharge:
    charge = RequestCharge(bot_id=bot_id, created_at=now, reserved_usd=estimate)
    db.add(charge)
    await db.flush()
    return charge


async def delete_charges(db: AsyncSession, bot_id: UUID, before: datetime) -> None:
    await db.execute(
        delete(RequestCharge).where(RequestCharge.bot_id == bot_id, RequestCharge.created_at < before)
    )
    await db.flush()


async def update_charge(db: AsyncSession, charge: RequestCharge, cost: Decimal | None) -> None:
    charge.cost_usd = cost
    await db.flush()


async def find_step_approval(db: AsyncSession, request_id: UUID, step: str) -> ToolApproval | None:
    return await db.scalar(
        select(ToolApproval)
        .where(ToolApproval.request_id == request_id, ToolApproval.step == step)
        .execution_options(populate_existing=True)
    )


async def list_approval_steps(db: AsyncSession, request_id: UUID) -> Sequence[str]:
    result = await db.scalars(select(ToolApproval.step).where(ToolApproval.request_id == request_id))
    return result.all()


async def create_approval(
    *,
    db: AsyncSession,
    bot_id: UUID,
    request_id: UUID,
    workflow_id: str,
    step: str,
    tool: str,
    arguments: str,
    expires_at: datetime,
) -> ToolApproval:
    item = ToolApproval(
        bot_id=bot_id,
        request_id=request_id,
        workflow_id=workflow_id,
        step=step,
        tool=tool,
        arguments=arguments,
        expires_at=expires_at,
    )
    db.add(item)
    await db.flush()
    return item


async def list_pending_approvals(db: AsyncSession, bot_id: UUID, now: datetime) -> Sequence[ToolApproval]:
    return (
        await db.scalars(
            select(ToolApproval)
            .where(
                ToolApproval.bot_id == bot_id, ToolApproval.approved.is_(None), ToolApproval.expires_at > now
            )
            .order_by(ToolApproval.expires_at)
        )
    ).all()


async def find_pending_approval(
    db: AsyncSession, bot_id: UUID, approval_id: UUID, now: datetime
) -> ToolApproval | None:
    return await db.scalar(
        select(ToolApproval)
        .where(
            ToolApproval.id == approval_id,
            ToolApproval.bot_id == bot_id,
            ToolApproval.approved.is_(None),
            ToolApproval.expires_at > now,
        )
        .with_for_update()
    )


async def update_approval(db: AsyncSession, item: ToolApproval, user_id: UUID, approved: bool) -> None:
    item.approved = approved
    item.reviewer_id = user_id
    await db.flush()
