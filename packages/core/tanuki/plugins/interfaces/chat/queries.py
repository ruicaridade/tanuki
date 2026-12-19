from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import (
    Select,
    and_,
    delete,
    exists,
    func,
    select,
    update,
)
from sqlalchemy.engine import RowMapping
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import aliased, with_expression

from tanuki.models.control import ToolApproval
from tanuki.models.event import EventRecord
from tanuki.plugins.interfaces.chat.models import ChatThread
from tanuki.plugins.interfaces.chat.schema import ThreadStatus
from tanuki.schema.events.api import ApiMessageReceived
from tanuki.schema.events.bot import TURN_OUTCOMES, BotTurnRequested


def _threads() -> Select[ChatThread]:
    pending = exists().where(
        EventRecord.type == BotTurnRequested.type,
        EventRecord.causation_id == ChatThread.last_message_id,
        ToolApproval.request_id == EventRecord.id,
        ToolApproval.approved.is_(None),
        ToolApproval.expires_at > func.now(),
    )
    return select(ChatThread).options(
        with_expression(
            ChatThread.awaiting_approval, and_(ChatThread.status == ThreadStatus.WORKING, pending)
        )
    )


async def get_settled_count(db: AsyncSession, user_id: UUID, bot_ids: Sequence[UUID]) -> int:
    statement = (
        select(func.count())
        .select_from(ChatThread)
        .where(ChatThread.user_id == user_id, ChatThread.bot_id.in_(bot_ids), ChatThread.archived)
    )
    return (await db.execute(statement)).scalar_one()


async def list_threads(
    *,
    db: AsyncSession,
    user_id: UUID,
    bot_ids: Sequence[UUID],
    archived: bool,
    before: UUID | None,
    search: str,
    limit: int,
) -> Sequence[ChatThread]:
    statement = _threads().where(
        ChatThread.user_id == user_id, ChatThread.bot_id.in_(bot_ids), ChatThread.archived == archived
    )
    if before is not None:
        statement = statement.where(ChatThread.last_message_id < before)
    if search:
        statement = statement.where(ChatThread.title.icontains(search, autoescape=True))
    return (await db.scalars(statement.order_by(ChatThread.last_message_id.desc()).limit(limit))).all()


async def find_thread(
    db: AsyncSession, user_id: UUID, bot_id: UUID, thread_id: UUID, *, lock: bool = False
) -> ChatThread | None:
    statement = _threads().where(
        ChatThread.user_id == user_id, ChatThread.bot_id == bot_id, ChatThread.id == thread_id
    )
    if lock:
        statement = statement.with_for_update()
    return await db.scalar(statement)


async def create_thread(
    *,
    db: AsyncSession,
    thread_id: UUID,
    user_id: UUID,
    bot_id: UUID,
    title: str,
    message_id: UUID,
    at: datetime,
) -> ChatThread:
    thread = ChatThread(
        id=thread_id, user_id=user_id, bot_id=bot_id, title=title, last_message_id=message_id, updated_at=at
    )
    thread.awaiting_approval = False
    db.add(thread)
    await db.flush()
    return thread


async def update_thread(
    *,
    db: AsyncSession,
    thread: ChatThread,
    title: str,
    archived: bool,
    status: ThreadStatus,
    last_message_id: UUID,
    updated_at: datetime,
) -> None:
    thread.status = status
    thread.title = title
    thread.archived = archived
    thread.last_message_id = last_message_id
    thread.updated_at = updated_at
    await db.flush()


async def update_idle_threads(
    db: AsyncSession, before: datetime, statuses: Sequence[ThreadStatus], limit: int
) -> Sequence[ChatThread]:
    candidates = (
        select(ChatThread.id)
        .where(
            ChatThread.archived.is_(False), ChatThread.updated_at <= before, ChatThread.status.in_(statuses)
        )
        .order_by(ChatThread.updated_at)
        .limit(limit)
        .with_for_update(skip_locked=True)
    )
    statement = (
        update(ChatThread)
        .where(ChatThread.id.in_(candidates))
        .values(archived=True, status=ThreadStatus.IDLE)
        .returning(ChatThread)
    )
    rows = (await db.scalars(statement)).all()
    await db.flush()
    return rows


async def delete_bot_threads(db: AsyncSession, bot_id: UUID) -> None:
    await db.execute(delete(ChatThread).where(ChatThread.bot_id == bot_id))
    await db.flush()


async def list_thread_messages(
    db: AsyncSession, thread: ChatThread, before: UUID | None, limit: int
) -> Sequence[RowMapping]:
    request = aliased(EventRecord)
    outcome = aliased(EventRecord)
    statement = (
        select(
            EventRecord.id,
            EventRecord.occurred_at,
            EventRecord.payload["text"].astext.label("text"),
            outcome.type.label("outcome"),
            outcome.payload["text"].astext.label("reply"),
        )
        .select_from(EventRecord)
        .join(request, and_(request.type == BotTurnRequested.type, request.causation_id == EventRecord.id))
        .outerjoin(outcome, and_(outcome.causation_id == request.id, outcome.type.in_(TURN_OUTCOMES)))
        .where(
            EventRecord.type == ApiMessageReceived.type,
            EventRecord.payload["user_id"].astext == str(thread.user_id),
            EventRecord.payload["bot_id"].astext == str(thread.bot_id),
            EventRecord.payload["session_id"].astext == thread.id.hex,
        )
    )
    if before is not None:
        statement = statement.where(EventRecord.id < before)
    result = await db.execute(statement.order_by(EventRecord.id.desc()).limit(limit))
    return result.mappings().all()
