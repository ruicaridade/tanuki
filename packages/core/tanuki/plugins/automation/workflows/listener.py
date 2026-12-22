from abc import abstractmethod
from dataclasses import replace
from functools import partial
from typing import ClassVar, override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.dependencies import AccessDep, IdentityDep
from tanuki.lib.engine.hooks import Hook, HookContext, Hooks, HookSource
from tanuki.lib.engine.injection import bind_hook
from tanuki.models.subscription import Subscription
from tanuki.plugins.automation.workflows import execution, triggers
from tanuki.plugins.automation.workflows.schema import WorkflowGraph
from tanuki.schema.events.base import Event


class TriggerListener(Hooks, HookSource):
    trigger_prefix: ClassVar[str]

    @abstractmethod
    async def triggered(
        self, subscription: Subscription, graph: WorkflowGraph, event: Event, context: HookContext
    ) -> None: ...

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Hook]:
        identifiers = await triggers.candidates(db=db, registry=self.tanuki.plugin_registry, event=event)
        return [self._listen(subscription_id=identifier) for identifier in identifiers]

    @override
    def resolve(self, name: str) -> Hook | None:
        identifier = self.target_of(name=name, prefix=self.trigger_prefix)
        return None if identifier is None else replace(self._listen(subscription_id=identifier), name=name)

    def _listen(self, subscription_id: UUID) -> Hook:
        return Hook(
            name=f"{self.name}.{self.trigger_prefix}{subscription_id}",
            run=bind_hook(owner=self, method=partial(self._receive, subscription_id)),
            subscription_id=subscription_id,
        )

    async def _receive(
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
        if authorized is not None:
            subscription, graph = authorized
            await self.triggered(subscription=subscription, graph=graph, event=event, context=context)
