from collections.abc import AsyncIterator
from typing import Annotated, TypedDict, cast

from fastapi import Depends, Request
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.context import PluginContext, TanukiContext
from tanuki.lib.engine.events import EventSink


class TanukiState(TypedDict):
    tanuki: TanukiContext


async def get_tanuki(request: Request) -> TanukiContext:
    state = cast(TanukiState, request.scope["state"])
    return state["tanuki"]


CurrentTanuki = Annotated[TanukiContext, Depends(get_tanuki)]
PluginContextDep = Annotated[PluginContext, Depends(get_tanuki)]


async def get_session(tanuki: CurrentTanuki) -> AsyncIterator[AsyncSession]:
    async with tanuki.session_factory() as session:
        yield session


Database = Annotated[AsyncSession, Depends(get_session)]


async def get_event_sink(db: Database, tanuki: CurrentTanuki) -> EventSink:
    return EventSink(db=db, store=tanuki.event_store)


EventSinkDep = Annotated[EventSink, Depends(get_event_sink)]
