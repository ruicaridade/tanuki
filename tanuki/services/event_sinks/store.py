from datetime import datetime
from typing import override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.tracing import current_trace_parent
from tanuki.proto.event import EventSinkProtocol, EventStoreProtocol
from tanuki.schema.events.base import Event


class StoreEventSink(EventSinkProtocol):
    def __init__(self, db: AsyncSession, store: EventStoreProtocol) -> None:
        self.db = db
        self.store = store

    @override
    async def emit(self, event: Event, available_at: datetime | None = None) -> None:
        traced = event.model_copy(update={"trace_parent": event.trace_parent or current_trace_parent()})
        await self.store.append(db=self.db, events=[traced], available_at=available_at)
