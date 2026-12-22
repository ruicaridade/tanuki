from typing import ClassVar

from tanuki.lib.dependencies import BotRegistryDep
from tanuki.lib.engine.hooks import HookContext, Hooks, hook
from tanuki.schema.events.tanuki import TanukiStarted


class BotHooks(Hooks):
    name: ClassVar[str] = "bots"

    @hook(TanukiStarted, name="sync_builtins", partition=lambda _event: "bots:builtins")
    async def sync_builtins(self, event: TanukiStarted, context: HookContext, bots: BotRegistryDep) -> None:
        await bots.sync_builtins()
