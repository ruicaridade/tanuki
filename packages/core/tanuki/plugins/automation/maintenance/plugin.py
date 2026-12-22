from collections.abc import AsyncGenerator, Mapping
from contextlib import asynccontextmanager
from dataclasses import replace
from datetime import timedelta
from decimal import Decimal
from functools import partial
from types import MappingProxyType
from typing import ClassVar, override
from uuid import UUID

from fastapi import APIRouter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.clock import utc_now
from tanuki.lib.context import PluginContext
from tanuki.lib.dependencies import AccessDep, IdentityDep
from tanuki.lib.engine.events import EventSink
from tanuki.lib.engine.hooks import Hook, HookContext, HookSource, hook
from tanuki.lib.engine.injection import bind_hook
from tanuki.models.bot import Bot
from tanuki.plugin.roles import TurnSource
from tanuki.plugin.turn import PluginTurn
from tanuki.plugin.workflow import WorkflowMaintainer
from tanuki.plugins.automation.maintenance import deadlines, queries, watchdog
from tanuki.plugins.automation.maintenance.audit import AuditHooks
from tanuki.plugins.automation.maintenance.dependencies import MaintenanceDep, get_maintenance
from tanuki.plugins.automation.maintenance.events import (
    RECOVERY_EVENTS,
    AuditCompleted,
    AuditRequested,
    ReviewTurn,
    RunCheckRequested,
    RunInspected,
    ScheduleCheckRequested,
)
from tanuki.plugins.automation.maintenance.prompts import review_input
from tanuki.plugins.automation.maintenance.recovery import RecoveryHooks, current
from tanuki.plugins.automation.maintenance.router import router
from tanuki.plugins.automation.maintenance.tools import MaintenanceTool
from tanuki.plugins.automation.schedules.events import ScheduleTriggered, TimerReviewRequested
from tanuki.plugins.automation.workflows import execution, triggers
from tanuki.plugins.automation.workflows.events import (
    StepBlocked,
)
from tanuki.plugins.automation.workflows.queries import find_definition
from tanuki.schema.access import TurnInitiator
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import (
    BotSubscriptionCreated,
    BotSubscriptionDeleted,
    BotTurnCompleted,
    BotTurnFailed,
    BotTurnRequested,
)
from tanuki.schema.events.tanuki import HookFailed, TanukiStarted
from tanuki.schema.turn import TurnInput
from tanuki.schema.workflow import RUN_GRACE, TimedTrigger
from tanuki.tools.base import ToolContext

WATCH = "watch:"
OWN_REPORTS = ("maintenance.report_", "workflows.report_")


class MaintenancePlugin(TurnSource, WorkflowMaintainer, RecoveryHooks, AuditHooks, HookSource):
    name: ClassVar[str] = "maintenance"
    previous_names: ClassVar[tuple[str, ...]] = ("workflows", "schedules", "dashboard")
    show_instructions_to_editors: ClassVar[bool] = True
    internal: ClassVar[bool] = True
    permissions = MaintenanceTool.permissions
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
        if repair_attempts < 0 or repair_budget < 0 or repair_cooldown < timedelta():
            raise PluginRegistrationError("Repair limits must be nonnegative.")
        if not 0 <= audit_rate <= 1 or audit_daily_limit < 0 or audit_daily_budget < 0:
            raise PluginRegistrationError("Check the audit sampling rate and limits.")

        self.verifier_models = MappingProxyType(dict(verifier_models or {}))
        self.verifier_fallbacks = MappingProxyType(dict(verifier_fallbacks or {}))
        self.audit_rate = audit_rate
        self.audit_daily_limit = audit_daily_limit
        self.audit_daily_budget = audit_daily_budget
        self.repair_attempts = repair_attempts
        self.repair_budget = repair_budget
        self.repair_cooldown = repair_cooldown

    @asynccontextmanager
    @override
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[None]:
        for mapping in (self.verifier_models, self.verifier_fallbacks):
            for model_id in {*mapping, *mapping.values()}:
                if not tanuki.models.exists(model_id=model_id):
                    raise PluginRegistrationError(f"Unknown model in verifier configuration: {model_id}")
        if any(primary == backup for primary, backup in self.verifier_fallbacks.items()):
            raise PluginRegistrationError("Choose a different fallback verifier.")
        yield

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        async with self.inject(provider=get_maintenance, events=context.events) as maintenance:
            yield PluginTurn(tools=[MaintenanceTool(db=db, maintenance=maintenance)])

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    @override
    async def verify(self, events: EventSink, workflow_id: UUID) -> None:
        async with self.inject(provider=get_maintenance, events=events) as maintenance:
            await maintenance.verify(workflow_id=workflow_id)

    @override
    async def forget(self, events: EventSink, workflow_id: UUID) -> None:
        await queries.delete_recovery(db=events.db, workflow_id=workflow_id)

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

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Hook]:
        if isinstance(event, Conversational):
            return []

        identifiers = await triggers.candidates(db=db, registry=self.tanuki.plugin_registry, event=event)
        return [self._watch(subscription_id=identifier) for identifier in identifiers]

    @override
    def resolve(self, name: str) -> Hook | None:
        identifier = self.target_of(name=name, prefix=WATCH)
        return None if identifier is None else replace(self._watch(subscription_id=identifier), name=name)

    @hook(BotSubscriptionCreated, name="watch", when=lambda event: event.event_type == ScheduleTriggered.type)
    async def watch(self, event: BotSubscriptionCreated, context: HookContext) -> None:
        await deadlines.arm(context=context, subscription_id=event.subscription_id)

    @hook(TanukiStarted, name="restore_checks")
    async def restore_checks(self, event: TanukiStarted, context: HookContext) -> None:
        await deadlines.restore(context=context)

    @hook(ScheduleCheckRequested, name="watch_next")
    async def watch_next(self, event: ScheduleCheckRequested, context: HookContext) -> None:
        await deadlines.arm(context=context, subscription_id=event.subscription_id, previous=event.at)

    @hook(BotSubscriptionDeleted, name="forget_review")
    async def forget_review(self, event: BotSubscriptionDeleted, context: HookContext) -> None:
        review = await current(context=context, workflow_id=event.subscription_id)
        if review is None or review.incident.workflow_id == event.subscription_id:
            await queries.delete_recovery(db=context.db, workflow_id=event.subscription_id)

    def _watch(self, subscription_id: UUID) -> Hook:
        return Hook(
            name=f"{self.name}.{WATCH}{subscription_id}",
            run=bind_hook(owner=self, method=partial(self._watch_event, subscription_id)),
        )

    async def _watch_event(
        self,
        subscription_id: UUID,
        event: Event,
        context: HookContext,
        access: AccessDep,
        identities: IdentityDep,
    ) -> None:
        authorized = await execution.authorized_event(
            subscription_id=subscription_id,
            event=event,
            context=context,
            access=access,
            identities=identities,
        )
        if authorized:
            await self._arm(subscription_id=subscription_id, event=event, context=context)

    @hook(TimerReviewRequested, name="stage_timer")
    async def stage_timer(
        self, event: TimerReviewRequested, context: HookContext, maintenance: MaintenanceDep
    ) -> None:
        await maintenance.stage_timer(event=event)

    @hook(TimedTrigger, name="watch_manual", when=lambda event: event.manual)
    async def watch_manual(self, event: TimedTrigger, context: HookContext) -> None:
        await self._arm(subscription_id=event.subscription_id, event=event, context=context)

    @hook(
        BotTurnRequested,
        name="watch_conversation",
        when=lambda event: event.subscription_id is not None,
    )
    async def watch_conversation(self, event: BotTurnRequested, context: HookContext) -> None:
        if event.subscription_id is None:
            return
        definition = await find_definition(db=context.db, subscription_id=event.subscription_id)
        if not definition or not definition.graph:
            return
        origin = await context.store.get_event(db=context.db, event_id=event.origin_event_id)
        if isinstance(origin, Conversational) and not isinstance(origin, TimedTrigger):
            await self._arm(
                subscription_id=event.subscription_id, event=origin, context=context, request_id=event.id
            )

    async def _arm(
        self, subscription_id: UUID, event: Event, context: HookContext, request_id: UUID | None = None
    ) -> None:
        await context.events.emit(
            event=RunCheckRequested(
                key=f"{RunCheckRequested.type}:{subscription_id}:{event.id}",
                workflow_id=subscription_id,
                run_id=event.id,
                request_id=request_id,
            ),
            delay=max(timedelta(), event.occurred_at + RUN_GRACE - utc_now()),
        )

    @hook(ScheduleCheckRequested, name="check_schedule")
    async def check_schedule(
        self, event: ScheduleCheckRequested, context: HookContext, access: AccessDep
    ) -> None:
        await watchdog.inspect_run(
            cooldown=self.repair_cooldown,
            context=context,
            access=access,
            workflow_id=event.subscription_id,
            at=event.at,
        )

    @hook(RunCheckRequested, name="check_run")
    async def check_run(self, event: RunCheckRequested, context: HookContext, access: AccessDep) -> None:
        if event.request_id and await queries.exists_answered_turn(
            db=context.db, request_id=event.request_id
        ):
            return
        await watchdog.inspect_run(
            cooldown=self.repair_cooldown,
            context=context,
            access=access,
            workflow_id=event.workflow_id,
            run_id=event.run_id,
        )

    @hook(StepBlocked, name="report_blocked")
    async def report_blocked(self, event: StepBlocked, context: HookContext, access: AccessDep) -> None:
        behavioural = False
        failure = f"Step {event.step_id} was blocked."
        if event.causation_id:
            cause = await context.store.get_event(db=context.db, event_id=event.causation_id)
            if isinstance(cause, BotTurnCompleted):
                behavioural = True
                failure = f"Step {event.step_id} returned an undeclared decision label."
        await watchdog.inspect_run(
            cooldown=self.repair_cooldown,
            context=context,
            access=access,
            workflow_id=event.workflow_id,
            run_id=event.run_id,
            failure=failure,
            behavioural=behavioural,
        )

    @hook(
        BotTurnFailed,
        name="report_failed_turn",
        when=lambda event: event.origin_plugin is not None,
    )
    async def report_failed_turn(self, event: BotTurnFailed, context: HookContext, access: AccessDep) -> None:
        await watchdog.failed_turn(cooldown=self.repair_cooldown, context=context, access=access, event=event)

    @hook(
        HookFailed,
        name="report_failed_action",
        when=lambda event: not event.hook.startswith(OWN_REPORTS),
    )
    async def report_failed_action(self, event: HookFailed, context: HookContext, access: AccessDep) -> None:
        source = await context.store.get_event(db=context.db, event_id=event.event_id)
        await watchdog.failed_action(
            cooldown=self.repair_cooldown, context=context, access=access, source=source
        )
