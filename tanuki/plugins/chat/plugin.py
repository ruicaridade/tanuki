from typing import ClassVar, override

from fastapi import APIRouter

from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.plugin import Plugin
from tanuki.plugins.chat import queries
from tanuki.plugins.chat.events import (
    ThreadCreated,
    ThreadUpdated,
)
from tanuki.plugins.chat.router import router
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotDeleted


class ChatPlugin(Plugin):
    name: ClassVar[str] = "chat"
    events: ClassVar[tuple[type[Event], ...]] = (ThreadCreated, ThreadUpdated)

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    def dashboard_router(self) -> APIRouter:
        return router

    @hook(BotDeleted, name="forget_threads")
    async def forget_threads(self, event: BotDeleted, context: HookContext) -> None:
        await queries.delete_bot_threads(db=context.db, bot_id=event.bot_id)
