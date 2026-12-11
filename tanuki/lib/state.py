from collections.abc import AsyncIterator
from typing import Annotated, TypedDict, cast

from fastapi import Depends, Request
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.events import EventSink
from tanuki.lib.runtime import TanukiRuntime


class TanukiState(TypedDict):
    runtime: TanukiRuntime


async def get_runtime(request: Request) -> TanukiRuntime:
    state = cast(TanukiState, request.scope["state"])
    return state["runtime"]


CurrentRuntime = Annotated[TanukiRuntime, Depends(get_runtime)]


async def get_session(runtime: CurrentRuntime) -> AsyncIterator[AsyncSession]:
    async with runtime.session_factory() as session:
        yield session


Database = Annotated[AsyncSession, Depends(get_session)]


async def get_event_sink(db: Database, runtime: CurrentRuntime) -> EventSink:
    return EventSink(db=db, store=runtime.event_store)


EventSinkDep = Annotated[EventSink, Depends(get_event_sink)]
