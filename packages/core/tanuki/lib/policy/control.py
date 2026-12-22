from datetime import timedelta
from decimal import Decimal
from uuid import UUID

from dbos import DBOS
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.control import ApprovalPendingError, ControlStoppedError
from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventSink
from tanuki.models.control import BotControl
from tanuki.queries import control
from tanuki.schema.events.bot import BotTurnRequested
from tanuki.schema.events.control import ApprovalRequested, approval_key


class TurnControl:
    def __init__(self, db: AsyncSession, events: EventSink, request: BotTurnRequested) -> None:
        self.db = db
        self.events = events
        self.request = request

    async def check(self, lock: bool = False) -> BotControl | None:
        policy = await control.find_control(db=self.db, bot_id=self.request.bot_id, lock=lock)
        if policy and policy.paused:
            raise ControlStoppedError("The bot is paused")
        return policy

    async def reserve(self) -> UUID | None:
        policy = await self.check(lock=True)
        if not policy:
            return None

        now = utc_now()
        await control.delete_charges(db=self.db, bot_id=policy.bot_id, before=now - timedelta(days=1))
        for period, requests, dollars in (
            (timedelta(hours=1), policy.hourly_requests, policy.hourly_usd),
            (timedelta(days=1), policy.daily_requests, policy.daily_usd),
        ):
            if requests is None and dollars is None:
                continue
            total, cost = await control.get_usage(db=self.db, bot_id=policy.bot_id, since=now - period)
            if requests is not None and total >= requests:
                raise ControlStoppedError("The bot reached its model request limit")
            if dollars is not None and cost >= dollars:
                raise ControlStoppedError("The bot reached its spending limit")
        charge = await control.create_charge(db=self.db, bot_id=policy.bot_id, now=now)
        return charge.id

    async def settle(self, charge_id: UUID, cost: Decimal | None) -> None:
        await control.update_charge_cost(db=self.db, charge_id=charge_id, cost=cost)
        policy = await self.check()

        if cost is None and policy is not None and policy.spending_limited:
            raise ControlStoppedError("The model has no known price, so the spending limit can't be applied")

    async def authorize(self, step: str, tool: str, arguments: str, require_approval: bool) -> None:
        policy = await self.check()
        if policy and tool in policy.denied_tools:
            raise ControlStoppedError("Tool access revoked")
        if not policy and not require_approval:
            return

        item = await control.find_step_approval(db=self.db, request_id=self.request.id, step=step)
        if not item:
            if not require_approval and (not policy or tool not in policy.approval_tools):
                return
            if DBOS.workflow_id is None:
                raise ControlStoppedError("Approval requires a durable workflow")
            item = await control.create_approval(
                db=self.db,
                bot_id=self.request.bot_id,
                request_id=self.request.id,
                step=step,
                workflow_id=DBOS.workflow_id,
                tool=tool,
                arguments=arguments,
                expires_at=utc_now() + timedelta(days=1),
            )
            await self.events.emit(
                event=ApprovalRequested(
                    key=approval_key(approval_id=item.id), bot_id=item.bot_id, approval_id=item.id, tool=tool
                )
            )

        if (
            item.arguments != arguments
            or item.tool != tool
            or item.expires_at <= utc_now()
            or item.approved is False
        ):
            raise ControlStoppedError("Tool approval was denied, expired or no longer matches")
        if item.approved is None:
            raise ApprovalPendingError(approval_id=item.id)
