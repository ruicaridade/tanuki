from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from dataclasses import replace
from functools import partial
from pathlib import Path
from typing import override
from uuid import UUID

from fastapi import APIRouter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.dependencies import AccessDep, BotRegistryDep, IdentityDep, NoticeDep, SubscriptionDep
from tanuki.lib.engine.hooks import Hook, HookContext, HookSource, hook
from tanuki.lib.engine.injection import bind_hook
from tanuki.lib.prompts import render, template_environment
from tanuki.plugin.base import SkillDirectory
from tanuki.plugin.turn import PluginTurn
from tanuki.plugins.automation.workflows import execution, queries, triggers
from tanuki.plugins.automation.workflows.dependencies import WorkflowCodeDep, get_workflows
from tanuki.plugins.automation.workflows.events import (
    ActionRequested,
    NotificationDelivered,
    StepBlocked,
    StepCompleted,
    StepReady,
    StepSkipped,
)
from tanuki.plugins.automation.workflows.router import legacy_router, router
from tanuki.plugins.automation.workflows.source import WorkflowSource
from tanuki.plugins.automation.workflows.tools import StateTool, WorkflowTool
from tanuki.proto import BotRegistryProtocol, SubscriptionManageProtocol
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import (
    BotDeleted,
    BotSubscriptionDeleted,
    BotTurnCompleted,
    BotTurnRequested,
)
from tanuki.schema.workflow import WorkflowReceiptMixin
from tanuki.tools.base import ToolContext

TEMPLATE = template_environment(directory=Path(__file__).parent / "prompts").get_template("automations.md.j2")
TRIGGER = "trigger:"
BLOCKED = "The latest run stopped at step {step}, because it wasn't allowed or couldn't deliver."


class WorkflowsPlugin(WorkflowSource, HookSource):
    permissions = (
        *WorkflowTool.permissions,
        *StateTool.permissions,
    )
    skill_directories = (SkillDirectory(path=Path(__file__).parent / "skills", scope="all"),)

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        async with self.inject(provider=get_workflows, events=context.events) as workflows:
            timer = self.tanuki.plugin_registry.timed_trigger
            turn = PluginTurn(
                instructions=render(template=TEMPLATE),
                tools=[WorkflowTool(db=db, workflows=workflows, timer=timer)],
            )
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
        identifiers = await triggers.candidates(db=db, registry=self.tanuki.plugin_registry, event=event)
        return [self._trigger(subscription_id=identifier) for identifier in identifiers]

    @override
    def resolve(self, name: str) -> Hook | None:
        identifier = self.target_of(name=name, prefix=TRIGGER)
        return None if identifier is None else replace(self._trigger(subscription_id=identifier), name=name)

    def _trigger(self, subscription_id: UUID) -> Hook:
        return Hook(
            name=f"{self.name}.{TRIGGER}{subscription_id}",
            run=bind_hook(owner=self, method=partial(self._start, subscription_id)),
            subscription_id=subscription_id,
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

    @hook(BotTurnRequested, name="branch", when=lambda event: event.subscription_id is not None)
    async def branch(self, event: BotTurnRequested, context: HookContext, access: AccessDep) -> None:
        await execution.start_branches(event=event, context=context, access=access)

    @hook(BotTurnCompleted, name="advance", when=lambda event: event.origin_plugin is not None)
    async def advance(self, event: BotTurnCompleted, context: HookContext, access: AccessDep) -> None:
        await execution.finish_turn(
            event=event, context=context, access=access, plugins=self.tanuki.plugin_registry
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
        await execution.confirm(event=event, context=context, plugins=self.tanuki.plugin_registry)

    @hook(ActionRequested, name="deliver", when=lambda event: event.kind == "output")
    async def deliver(self, event: ActionRequested, context: HookContext, access: AccessDep) -> None:
        await execution.deliver(
            event=event, context=context, access=access, plugins=self.tanuki.plugin_registry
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
            plugins=self.tanuki.plugin_registry,
            code=code,
        )

    @hook(StepBlocked, name="report_blocked")
    async def report_blocked(self, event: StepBlocked, context: HookContext, notices: NoticeDep) -> None:
        await notices.tell_home(
            subscription_id=event.workflow_id, text=BLOCKED.format(step=event.step_id), topic="failed"
        )

    @hook(NotificationDelivered, name="share_warning", when=lambda event: event.watchdog)
    async def share_warning(
        self, event: NotificationDelivered, context: HookContext, notices: NoticeDep
    ) -> None:
        await notices.tell_home(
            subscription_id=event.workflow_id,
            text=f"{event.title}. {event.text}",
            topic=f"warning:{event.id}",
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
