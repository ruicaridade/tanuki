from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from datetime import timedelta
from typing import ClassVar, override
from uuid import UUID

from fastapi import APIRouter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.dependencies import TurnHistoryDep
from tanuki.lib.engine.hooks import HookContext, Schedule, hook
from tanuki.plugin.base import Plugin
from tanuki.plugin.turn import PluginTurn
from tanuki.plugins.interfaces.chat import queries
from tanuki.plugins.interfaces.chat.events import ThreadCreated, ThreadStatusChanged, ThreadUpdated
from tanuki.plugins.interfaces.chat.models import ChatThread
from tanuki.plugins.interfaces.chat.router import router
from tanuki.plugins.interfaces.chat.schema import INPUT_MARKER, ThreadStatus, needs_input
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import (
    TURN_OUTCOME_TYPES,
    BotDeleted,
    BotTurnCompleted,
    BotTurnEvent,
    BotTurnRequested,
    BotTurnSkipped,
)
from tanuki.schema.events.tanuki import ScheduleFired
from tanuki.tools.base import ToolContext

SETTLE = "chat.settle"
IDLE_PERIOD = timedelta(hours=48)


async def _thread(db: AsyncSession, event: BotTurnEvent, *, lock: bool) -> ChatThread | None:
    source, _, key = event.conversation_key.partition(":")
    user, _, session = key.partition(":")
    if source != "api":
        return None

    try:
        user_id = UUID(hex=user)
        thread_id = UUID(hex=session)
    except ValueError:
        return None

    return await queries.find_thread(
        db=db, user_id=user_id, bot_id=event.bot_id, thread_id=thread_id, lock=lock
    )


class ChatPlugin(Plugin):
    name: ClassVar[str] = "chat"
    events: ClassVar[tuple[type[Event], ...]] = (ThreadCreated, ThreadStatusChanged, ThreadUpdated)
    schedules: ClassVar[tuple[Schedule, ...]] = (Schedule(name=SETTLE, cron="0 * * * * *"),)

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    def dashboard_router(self) -> APIRouter:
        return router

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        request = context.events.cause
        instructions = None
        if (
            isinstance(request, BotTurnRequested)
            and request.origin_plugin is None
            and await _thread(db=db, event=request, lock=False) is not None
        ):
            instructions = (
                "When you cannot proceed without the user's answer or decision, ask a clear question "
                f"and append {INPUT_MARKER} on a line by itself at the very end. "
                "Omit the marker for completed work and optional follow-up questions."
            )
        yield PluginTurn(instructions=instructions)

    @hook(
        BotTurnEvent,
        name="finish_thread",
        when=lambda event: event.origin_plugin is None and isinstance(event, TURN_OUTCOME_TYPES),
    )
    async def finish_thread(
        self, event: BotTurnEvent, context: HookContext, *, history: TurnHistoryDep
    ) -> None:
        if isinstance(event, BotTurnSkipped) and event.answered_by is not None:
            return

        thread = await _thread(db=context.db, event=event, lock=True)
        if thread is None or thread.status != ThreadStatus.WORKING:
            return

        if event.origin_event_id != thread.last_message_id:
            latest = await history.find_turn_outcome(origin_event_id=thread.last_message_id)
            if not isinstance(latest, BotTurnSkipped) or latest.answered_by != event.origin_event_id:
                return

        status = ThreadStatus.FAILED
        if isinstance(event, BotTurnCompleted):
            status = ThreadStatus.NEEDS_INPUT if needs_input(text=event.text) else ThreadStatus.DONE

        await queries.update_thread(
            db=context.db,
            thread=thread,
            title=thread.title,
            archived=thread.archived,
            last_message_id=thread.last_message_id,
            updated_at=event.occurred_at,
            status=status,
        )
        await context.events.emit(event=ThreadStatusChanged.from_thread(thread=thread))

    @hook(ScheduleFired, name="settle", when=lambda event: event.name == SETTLE)
    async def settle(self, event: ScheduleFired, context: HookContext) -> None:
        threads = await queries.update_idle_threads(
            db=context.db,
            before=event.at - IDLE_PERIOD,
            statuses=(ThreadStatus.IDLE, ThreadStatus.DONE, ThreadStatus.FAILED),
            limit=200,
        )
        for thread in threads:
            await context.events.emit(event=ThreadStatusChanged.from_thread(thread=thread))

    @hook(BotDeleted, name="forget_threads")
    async def forget_threads(self, event: BotDeleted, context: HookContext) -> None:
        await queries.delete_bot_threads(db=context.db, bot_id=event.bot_id)
