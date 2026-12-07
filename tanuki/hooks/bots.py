from typing import ClassVar

from tanuki.lib.dependencies import build_bot_service
from tanuki.lib.plugin import HookContext, Plugin, hook
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotCreated, BotDeleted, BotUpdated
from tanuki.schema.events.tanuki import TanukiStarted


class BotsPlugin(Plugin):
    name: ClassVar[str] = "bots"
    events: ClassVar[tuple[type[Event], ...]] = (TanukiStarted, BotCreated, BotUpdated, BotDeleted)

    @hook(TanukiStarted)
    async def sync_builtins(self, event: TanukiStarted, context: HookContext) -> None:
        await build_bot_service(db=context.db, runtime=self.runtime, events=context).sync_builtins()

    @hook(BotCreated)
    async def create_harness(self, event: BotCreated, context: HookContext) -> None:
        await self._provision(event=event, context=context)

    @hook(BotUpdated, when=lambda event: event.harness_changed)
    async def update_harness(self, event: BotUpdated, context: HookContext) -> None:
        await self._provision(event=event, context=context)

    @hook(BotDeleted, when=lambda event: event.harness_id is not None)
    async def delete_harness(self, event: BotDeleted, context: HookContext) -> None:
        if event.harness_id is not None:
            await build_bot_service(db=context.db, runtime=self.runtime, events=context).remove_harness(
                harness_id=event.harness_id
            )

    async def _provision(self, event: BotCreated | BotUpdated, context: HookContext) -> None:
        bots = build_bot_service(db=context.db, runtime=self.runtime, events=context)
        bot = await bots.find_bot(bot_id=event.bot_id)

        if bot is not None:
            await bots.provision(bot=bot)
