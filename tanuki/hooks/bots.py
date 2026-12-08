from datetime import timedelta
from typing import ClassVar

from tanuki.errors.harness import HarnessBusyError
from tanuki.lib.clock import utc_now
from tanuki.lib.dependencies import build_bot_service
from tanuki.lib.plugin import HookContext, Plugin, Retry, hook
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import (
    BotCreated,
    BotDeleted,
    BotHarnessRequested,
    BotMemoryRequested,
    BotUpdated,
)
from tanuki.schema.events.tanuki import TanukiStarted

HARNESS_CHECK_DELAY = timedelta(seconds=15)
HARNESS_CHECKS = 40


class BotsPlugin(Plugin):
    name: ClassVar[str] = "bots"
    events: ClassVar[tuple[type[Event], ...]] = (
        TanukiStarted,
        BotCreated,
        BotUpdated,
        BotHarnessRequested,
        BotMemoryRequested,
        BotDeleted,
    )

    @hook(TanukiStarted)
    async def sync_builtins(self, event: TanukiStarted, context: HookContext) -> None:
        await build_bot_service(db=context.db, runtime=self.runtime, events=context).sync_builtins()

    @hook(TanukiStarted)
    async def reconcile_harnesses(self, event: TanukiStarted, context: HookContext) -> None:
        await build_bot_service(db=context.db, runtime=self.runtime, events=context).reconcile_harnesses()

    @hook(BotCreated, attempts=HARNESS_CHECKS)
    async def create_harness(self, event: BotCreated, context: HookContext) -> None:
        await self._provision(event=event, context=context)

    @hook(BotUpdated, when=lambda event: event.harness_changed, attempts=HARNESS_CHECKS)
    async def update_harness(self, event: BotUpdated, context: HookContext) -> None:
        await self._provision(event=event, context=context)

    @hook(BotHarnessRequested, attempts=HARNESS_CHECKS)
    async def watch_harness(self, event: BotHarnessRequested, context: HookContext) -> None:
        bots = build_bot_service(db=context.db, runtime=self.runtime, events=context)

        if await bots.refresh_harness(bot_id=event.bot_id):
            raise Retry(
                reason=f"bot {event.name!r} is still provisioning", at=utc_now() + HARNESS_CHECK_DELAY
            )

    @hook(BotMemoryRequested, attempts=HARNESS_CHECKS)
    async def watch_memory(self, event: BotMemoryRequested, context: HookContext) -> None:
        bots = build_bot_service(db=context.db, runtime=self.runtime, events=context)

        try:
            pending = await bots.refresh_memory(bot_id=event.bot_id)
        except HarnessBusyError as error:
            raise Retry(reason=error.reason, at=utc_now() + HARNESS_CHECK_DELAY) from error

        if pending:
            raise Retry(
                reason=f"bot {event.name!r} memory is still creating", at=utc_now() + HARNESS_CHECK_DELAY
            )

    @hook(BotDeleted, when=lambda event: event.harness_id is not None or event.memory_id is not None)
    async def delete_harness(self, event: BotDeleted, context: HookContext) -> None:
        bots = build_bot_service(db=context.db, runtime=self.runtime, events=context)

        if event.harness_id is not None:
            await bots.remove_harness(harness_id=event.harness_id)

        if event.memory_id is not None:
            await bots.remove_memory(memory_id=event.memory_id)

    async def _provision(self, event: BotCreated | BotUpdated, context: HookContext) -> None:
        bots = build_bot_service(db=context.db, runtime=self.runtime, events=context)
        bot = await bots.find_bot(bot_id=event.bot_id)

        if bot is None:
            return

        try:
            await bots.provision(bot=bot)
        except HarnessBusyError as error:
            raise Retry(reason=error.reason, at=utc_now() + HARNESS_CHECK_DELAY) from error
