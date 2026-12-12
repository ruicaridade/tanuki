from typing import ClassVar, override

from fastapi import APIRouter

from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.plugin import Plugin
from tanuki.plugins.dashboard import queries
from tanuki.plugins.dashboard.events import WorkflowSaved
from tanuki.plugins.dashboard.router import router
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotDeleted, BotSubscriptionDeleted


class DashboardPlugin(Plugin):
    name: ClassVar[str] = "dashboard"
    events: ClassVar[tuple[type[Event], ...]] = (WorkflowSaved,)

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    @hook(BotSubscriptionDeleted, name="forget_layout")
    async def forget_layout(self, event: BotSubscriptionDeleted, context: HookContext) -> None:
        await queries.delete_layout(db=context.db, subscription_id=event.subscription_id)

    @hook(BotDeleted, name="forget_layouts")
    async def forget_layouts(self, event: BotDeleted, context: HookContext) -> None:
        await queries.delete_bot_layouts(db=context.db, bot_id=event.bot_id)
