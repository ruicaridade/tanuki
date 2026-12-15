from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from dataclasses import replace
from functools import partial
from pathlib import Path
from typing import override
from uuid import UUID

from fastapi import APIRouter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.dependencies import AccessDep, BotRegistryDep, IdentityDep, SubscriptionDep
from tanuki.lib.hooks import Hook, HookContext, HookSource, hook
from tanuki.lib.injection import bind_hook, inject
from tanuki.lib.plugin import PluginTurn, SkillDirectory
from tanuki.plugins.workflows import execution, queries, triggers
from tanuki.plugins.workflows.dependencies import WorkflowCodeDep, get_workflows
from tanuki.plugins.workflows.events import (
    ActionRequested,
    StepCompleted,
    StepReady,
    StepSkipped,
)
from tanuki.plugins.workflows.router import legacy_router, router
from tanuki.plugins.workflows.source import WorkflowSource
from tanuki.plugins.workflows.tools import WorkflowTool
from tanuki.proto import BotRegistryProtocol, SubscriptionManageProtocol
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotDeleted, BotSubscriptionDeleted, BotTurnCompleted, BotTurnRequested
from tanuki.schema.workflow import WorkflowReceiptMixin
from tanuki.tools.base import ToolContext

TRIGGER_PREFIX = "workflows.trigger:"


class WorkflowsPlugin(WorkflowSource, HookSource):
    skill_directories = (SkillDirectory(path=Path(__file__).parent / "skills", scope="all"),)

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        async with inject(provider=get_workflows, runtime=self.runtime, events=context.events) as workflows:
            yield PluginTurn(tools=[WorkflowTool(db=db, workflows=workflows)])

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    def dashboard_router(self) -> APIRouter:
        return legacy_router

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Hook]:
        return [
            self._trigger(subscription_id=identifier)
            for identifier in await triggers.candidates(db=db, event=event)
        ]

    @override
    def resolve(self, name: str) -> Hook | None:
        owner, _, binding_name = name.partition(".")
        current = f"{self.name}.{binding_name}" if owner in self.previous_names else name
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
        await execution.finish_turn(event=event, context=context, access=access)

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
