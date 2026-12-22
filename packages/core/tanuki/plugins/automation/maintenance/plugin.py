from collections.abc import AsyncGenerator, Mapping
from contextlib import asynccontextmanager
from datetime import timedelta
from decimal import Decimal
from typing import ClassVar, override

from fastapi import APIRouter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.context import PluginContext
from tanuki.models.bot import Bot
from tanuki.plugin.roles import TurnSource
from tanuki.plugin.turn import PluginTurn
from tanuki.plugins.automation.maintenance import queries
from tanuki.plugins.automation.maintenance.dependencies import get_reports
from tanuki.plugins.automation.maintenance.events import (
    RECOVERY_EVENTS,
    AuditCompleted,
    AuditRequested,
    ReviewTurn,
    RunCheckRequested,
    RunInspected,
    ScheduleCheckRequested,
)
from tanuki.plugins.automation.maintenance.hooks import MaintenanceHooks
from tanuki.plugins.automation.maintenance.policy import MaintenancePolicy
from tanuki.plugins.automation.maintenance.prompts import review_input
from tanuki.plugins.automation.maintenance.router import router
from tanuki.plugins.automation.maintenance.tools import MaintenanceTool
from tanuki.plugins.automation.schedules.events import TimerReviewRequested
from tanuki.plugins.automation.workflows.events import WorkflowReviewRequested
from tanuki.schema.access import TurnInitiator
from tanuki.schema.events.base import Event
from tanuki.schema.turn import TurnInput
from tanuki.tools.base import ToolContext


class MaintenancePlugin(TurnSource, MaintenanceHooks):
    name: ClassVar[str] = "maintenance"
    previous_names: ClassVar[tuple[str, ...]] = ("workflows", "schedules", "dashboard")
    show_instructions_to_editors: ClassVar[bool] = True
    internal: ClassVar[bool] = True
    permissions = MaintenanceTool.permissions
    handles: ClassVar[tuple[type[Event], ...]] = (WorkflowReviewRequested, TimerReviewRequested)
    events: ClassVar[tuple[type[Event], ...]] = (
        *RECOVERY_EVENTS,
        RunInspected,
        RunCheckRequested,
        ScheduleCheckRequested,
        AuditRequested,
        AuditCompleted,
    )

    def __init__(
        self,
        *,
        verifier_models: Mapping[str, str] | None = None,
        verifier_fallbacks: Mapping[str, str] | None = None,
        audit_rate: float = 0.05,
        audit_daily_limit: int = 10,
        audit_daily_budget: Decimal = Decimal("0.25"),
        repair_attempts: int = 3,
        repair_budget: Decimal = Decimal("1"),
        repair_cooldown: timedelta = timedelta(hours=1),
    ) -> None:
        self.policy = MaintenancePolicy(
            verifier_models=dict(verifier_models or {}),
            verifier_fallbacks=dict(verifier_fallbacks or {}),
            audit_rate=audit_rate,
            audit_daily_limit=audit_daily_limit,
            audit_daily_budget=audit_daily_budget,
            repair_attempts=repair_attempts,
            repair_budget=repair_budget,
            repair_cooldown=repair_cooldown,
        )

    @asynccontextmanager
    @override
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[MaintenancePolicy]:
        self.policy.check_models(models=tanuki.models)
        yield self.policy

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        async with self.inject(provider=get_reports, events=context.events) as reports:
            yield PluginTurn(tools=[MaintenanceTool(db=db, reports=reports)])

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    @override
    async def initiator(self, db: AsyncSession, event: Event) -> TurnInitiator | None:
        return None

    @override
    async def compose_turn(self, db: AsyncSession, event: Event, bot: Bot) -> TurnInput | None:
        if not isinstance(event, ReviewTurn) or event.incident.bot_id != bot.id:
            return None

        review_id = event.review_id if isinstance(event, AuditRequested) else event.id
        if await queries.find_recovery(db=db, workflow_id=event.incident.workflow_id) != review_id:
            return None

        return review_input(event=event)
