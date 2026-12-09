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
        await build_bot_service(db=context.db, runtime=self.runtime, events=context.events).sync_builtins()
