from typing import ClassVar

from tanuki.lib.dependencies import build_bot_service
from tanuki.lib.hooks import HookContext, Hooks, hook
from tanuki.schema.events.tanuki import TanukiStarted


class BotHooks(Hooks):
    name: ClassVar[str] = "bots"

    @hook(TanukiStarted, name="sync_builtins")
    async def sync_builtins(self, event: TanukiStarted, context: HookContext) -> None:
        await build_bot_service(db=context.db, runtime=self.runtime, events=context.events).sync_builtins()
