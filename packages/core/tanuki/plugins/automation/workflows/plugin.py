from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from dataclasses import replace
from datetime import timedelta
from functools import partial
from pathlib import Path
from typing import override
from uuid import UUID

from fastapi import APIRouter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.dependencies import AccessDep, BotRegistryDep, IdentityDep, SubscriptionDep
from tanuki.lib.hooks import Hook, HookContext, HookSource, hook
from tanuki.lib.injection import bind_hook, inject
from tanuki.lib.plugin import PluginTurn, SkillDirectory
from tanuki.plugins.automation.schedules.events import (
    ScheduleCheckRequested,
    ScheduleTriggered,
    TimerReviewRequested,
)
from tanuki.plugins.automation.workflows import execution, queries, revisions, triggers, watchdog
from tanuki.plugins.automation.workflows.audit import AuditHooks
from tanuki.plugins.automation.workflows.dependencies import WorkflowCodeDep, get_workflows
from tanuki.plugins.automation.workflows.events import (
    ActionRequested,
    Incident,
    RunCheckRequested,
    StepBlocked,
    StepCompleted,
    StepReady,
    StepSkipped,
    VerificationRequested,
)
from tanuki.plugins.automation.workflows.recovery import RecoveryHooks, current
from tanuki.plugins.automation.workflows.router import legacy_router, router
from tanuki.plugins.automation.workflows.schema import Automation, WorkflowCreate
from tanuki.plugins.automation.workflows.source import WorkflowSource
from tanuki.plugins.automation.workflows.tools import StateTool, WorkflowTool
from tanuki.proto import BotRegistryProtocol, SubscriptionManageProtocol
from tanuki.queries.user import find_user
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import (
    BotDeleted,
    BotSubscriptionDeleted,
    BotTurnCompleted,
    BotTurnFailed,
    BotTurnRequested,
)
from tanuki.schema.events.tanuki import HookFailed
from tanuki.schema.subscription import SubscriptionDetail, SubscriptionOrigin
from tanuki.schema.workflow import RUN_GRACE, WorkflowReceiptMixin
from tanuki.tools.base import ToolContext

WATCH_PREFIX = "workflows.watch:"
TRIGGER_PREFIX = "workflows.trigger:"


class WorkflowsPlugin(WorkflowSource, RecoveryHooks, AuditHooks, HookSource):
    permissions = (
        *WorkflowTool.permissions,
        *StateTool.permissions,
    )
    skill_directories = (SkillDirectory(path=Path(__file__).parent / "skills", scope="all"),)

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        async with inject(provider=get_workflows, runtime=self.runtime, events=context.events) as workflows:
            schedules = "schedules" in self.runtime.plugin_registry.plugins
            turn = PluginTurn(tools=[WorkflowTool(db=db, workflows=workflows, schedules=schedules)])
            request = context.events.cause
            if isinstance(context.origin, StepReady):
                turn.tools.append(StateTool(workflows=workflows, workflow_id=context.origin.workflow_id))
            elif (
                isinstance(context.origin, Conversational)
                and context.origin.background
                and isinstance(request, BotTurnRequested)
                and request.subscription_id
            ):
                turn.tools.append(StateTool(workflows=workflows, workflow_id=request.subscription_id))
            yield turn

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    def dashboard_router(self) -> APIRouter:
        return legacy_router

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Hook]:
        identifiers = await triggers.candidates(db=db, event=event)
        hooks = [self._trigger(subscription_id=identifier) for identifier in identifiers]
        if not isinstance(event, Conversational):
            hooks.extend(self._watch(subscription_id=identifier) for identifier in identifiers)
        return hooks

    @override
    def resolve(self, name: str) -> Hook | None:
        owner, _, binding_name = name.partition(".")
        current = f"{self.name}.{binding_name}" if owner in self.previous_names else name
        if current.startswith(WATCH_PREFIX):
            try:
                return self._watch(subscription_id=UUID(current.removeprefix(WATCH_PREFIX)))
            except ValueError:
                return None
        if not current.startswith(TRIGGER_PREFIX):
            if current != name:
                for binding in self.bindings():
                    if binding.hook.name == current:
                        return replace(binding.hook, name=name)
            return None
        try:
            identifier = UUID(current.removeprefix(TRIGGER_PREFIX))
        except ValueError:
            return None
        return replace(self._trigger(subscription_id=identifier), name=name)

    def _watch(self, subscription_id: UUID) -> Hook:
        return Hook(
            name=f"{WATCH_PREFIX}{subscription_id}",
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
    async def stage_timer(self, event: TimerReviewRequested, context: HookContext) -> None:
        source = (
            await context.store.get_event(db=context.db, event_id=event.causation_id)
            if event.causation_id
            else None
        )
        user = await find_user(db=context.db, user_id=event.user_id)
        if (
            not user
            or not isinstance(source, BotTurnRequested)
            or source.initiator_user_id != event.user_id
            or source.bot_id != event.bot_id
        ):
            return
        plan = WorkflowCreate(title="Scheduled turn", draft=True, subscription=event.subscription)
        subscription = SubscriptionDetail(
            id=event.draft_id,
            created_at=event.occurred_at,
            created_by=user.actor_id,
            origin=SubscriptionOrigin.BOT,
            **event.subscription.model_dump(),
        )
        await queries.create_definition(
            db=context.db, bot_id=event.bot_id, subscription=subscription, definition=plan
        )
        revision = await revisions.record(
            db=context.db,
            sink=context.events,
            workflow_id=event.draft_id,
            bot_id=event.bot_id,
            user_id=event.user_id,
            plan=plan,
            origin=SubscriptionOrigin.BOT,
            cause=source,
        )
        base = Automation.from_plan(plan=plan)
        check = VerificationRequested(
            authoring_conversation=source.conversation_key,
            correlation_id=revision.id,
            incident=Incident(
                workflow_id=event.draft_id,
                bot_id=event.bot_id,
                user_id=event.user_id,
                title=plan.title,
                occurrence="activation",
                failure="Timer verification failed",
                revision_id=revision.id,
                family_id=revision.family_id,
                intent="\n".join(revision.requests),
                base=base,
                plan=base,
                initial=True,
                draft=True,
            ),
        )
        await queries.update_recovery(db=context.db, workflow_id=event.draft_id, event_id=check.id)
        await context.events.emit(event=check)

    @hook(ScheduleTriggered, name="watch_manual", when=lambda event: event.manual)
    async def watch_manual(self, event: ScheduleTriggered, context: HookContext) -> None:
        await self._arm(subscription_id=event.subscription_id, event=event, context=context)

    @hook(
        BotTurnRequested,
        name="watch_conversation",
        when=lambda event: (
            event.subscription_id is not None
            and event.origin_plugin != "schedules"
            and not WorkflowSource.owns_turn(origin=event.origin_plugin)
        ),
    )
    async def watch_conversation(self, event: BotTurnRequested, context: HookContext) -> None:
        if event.subscription_id is None:
            return
        definition = await queries.find_definition(db=context.db, subscription_id=event.subscription_id)
        if not definition or not definition.graph:
            return
        origin = await context.store.get_event(db=context.db, event_id=event.origin_event_id)
        if isinstance(origin, Conversational):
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
        when=lambda event: not event.hook.startswith("workflows.report_"),
    )
    async def report_failed_action(self, event: HookFailed, context: HookContext, access: AccessDep) -> None:
        source = await context.store.get_event(db=context.db, event_id=event.event_id)
        await watchdog.failed_action(
            cooldown=self.repair_cooldown, context=context, access=access, source=source
        )

    def _trigger(self, subscription_id: UUID) -> Hook:
        return Hook(
            name=f"{TRIGGER_PREFIX}{subscription_id}",
            run=bind_hook(owner=self, method=partial(self._start, subscription_id)),
        )

    async def _start(
        self,
        subscription_id: UUID,
        event: Event,
        context: HookContext,
        access: AccessDep,
        identities: IdentityDep,
    ) -> None:
        await execution.start_event(
            subscription_id=subscription_id,
            event=event,
            context=context,
            access=access,
            identities=identities,
        )

    @hook(BotTurnRequested, name="branch", when=lambda event: event.origin_plugin == "schedules")
    async def branch(self, event: BotTurnRequested, context: HookContext, access: AccessDep) -> None:
        await execution.start_branches(event=event, context=context, access=access)

    @hook(BotTurnCompleted, name="advance", when=lambda event: event.origin_plugin is not None)
    async def advance(self, event: BotTurnCompleted, context: HookContext, access: AccessDep) -> None:
        await execution.finish_turn(
            event=event, context=context, access=access, plugins=self.runtime.plugin_registry
        )

    @hook(StepCompleted, name="continue_workflow")
    async def continue_workflow(self, event: StepCompleted, context: HookContext, access: AccessDep) -> None:
        await execution.advance(event=event, context=context, access=access)

    @hook(StepSkipped, name="skip_workflow_branch")
    async def skip_workflow_branch(self, event: StepSkipped, context: HookContext, access: AccessDep) -> None:
        await execution.advance(event=event, context=context, access=access)

    @hook(
        Event,
        name="confirm_delivery",
        when=lambda event: isinstance(event, WorkflowReceiptMixin) and event.causation_id is not None,
    )
    async def confirm_delivery(self, event: Event, context: HookContext) -> None:
        await execution.confirm(event=event, context=context, plugins=self.runtime.plugin_registry)

    @hook(ActionRequested, name="deliver", when=lambda event: event.kind == "output")
    async def deliver(self, event: ActionRequested, context: HookContext, access: AccessDep) -> None:
        await execution.deliver(
            event=event, context=context, access=access, plugins=self.runtime.plugin_registry
        )

    @hook(ActionRequested, name="run_code", when=lambda event: event.kind == "code", external_write=True)
    async def run_code(
        self,
        event: ActionRequested,
        context: HookContext,
        access: AccessDep,
        identities: IdentityDep,
        code: WorkflowCodeDep,
    ) -> None:
        await execution.run_code(
            event=event,
            context=context,
            access=access,
            identities=identities,
            plugins=self.runtime.plugin_registry,
            code=code,
        )

    @hook(BotSubscriptionDeleted, name="forget_layout")
    async def forget_layout(
        self,
        event: BotSubscriptionDeleted,
        context: HookContext,
        bots: BotRegistryDep,
        subscriptions: SubscriptionDep,
    ) -> None:
        if event.event_type == StepReady.type:
            return
        review = await current(context=context, workflow_id=event.subscription_id)
        if not review or review.incident.workflow_id == event.subscription_id:
            await queries.delete_recovery(db=context.db, workflow_id=event.subscription_id)
        await queries.delete_state(db=context.db, workflow_id=event.subscription_id)
        await self._cleanup(
            db=context.db,
            subscription_id=event.subscription_id,
            bots=bots,
            subscriptions=subscriptions,
            actor=event.deleted_by,
            user_id=event.deleted_by_user_id,
        )
        await queries.delete_definition(db=context.db, subscription_id=event.subscription_id)

    @hook(BotDeleted, name="forget_layouts")
    async def forget_layouts(
        self, event: BotDeleted, context: HookContext, bots: BotRegistryDep, subscriptions: SubscriptionDep
    ) -> None:
        for subscription in await queries.list_dependent_subscriptions(db=context.db, bot_id=event.bot_id):
            bot = await bots.find_bot(bot_id=subscription.bot_id)
            if bot:
                await subscriptions.unsubscribe(
                    bot=bot, subscription_id=subscription.id, deleted_by="workflows", deleted_by_user_id=None
                )
        for identifier in await queries.list_definition_ids(db=context.db, bot_id=event.bot_id):
            await self._cleanup(
                db=context.db,
                subscription_id=identifier,
                bots=bots,
                subscriptions=subscriptions,
                actor="workflows",
                user_id=None,
            )
        await queries.delete_bot_state(db=context.db, bot_id=event.bot_id)
        await queries.delete_bot_definitions(db=context.db, bot_id=event.bot_id)

    async def _cleanup(
        self,
        *,
        db: AsyncSession,
        subscription_id: UUID,
        bots: BotRegistryProtocol,
        subscriptions: SubscriptionManageProtocol,
        actor: str,
        user_id: UUID | None,
    ) -> None:
        children = await queries.list_children(db=db, subscription_id=subscription_id)
        for child in children:
            bot = await bots.find_bot(bot_id=child.bot_id)
            if bot:
                await subscriptions.unsubscribe(
                    bot=bot, subscription_id=child.id, deleted_by=actor, deleted_by_user_id=user_id
                )
