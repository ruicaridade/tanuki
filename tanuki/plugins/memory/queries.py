from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from pydantic_ai.messages import ModelMessage
from sqlalchemy import String, delete, exists, func, select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import load_only

from tanuki.plugins.memory.models import MemoryMessage
from tanuki.plugins.memory.schema import TranscriptRole

HEADLINE_OPTIONS = (
    "MaxFragments=2, MaxWords=30, MinWords=12, FragmentDelimiter=' … ', StartSel=**, StopSel=**"
)
SEARCH_CONFIG = "english"


async def exists_memory_session(
    db: AsyncSession, *, session_id: str, bot_id: UUID, memory_actor_ids: Sequence[str]
) -> bool:
    result = await db.execute(
        select(
            exists().where(
                MemoryMessage.session_id == session_id,
                MemoryMessage.bot_id == bot_id,
                MemoryMessage.memory_actor_id.in_(memory_actor_ids),
            )
        )
    )
    return result.scalar_one()


async def get_memory_message_count(db: AsyncSession, session_id: str) -> int:
    result = await db.execute(
        select(func.count()).select_from(MemoryMessage).where(MemoryMessage.session_id == session_id)
    )
    return result.scalar_one()


async def create_memory_messages(
    db: AsyncSession,
    *,
    session_id: str,
    bot_id: UUID,
    memory_actor_id: str,
    start: int,
    entries: Sequence[tuple[TranscriptRole, str, ModelMessage]],
) -> None:
    db.add_all(
        MemoryMessage(
            session_id=session_id,
            bot_id=bot_id,
            memory_actor_id=memory_actor_id,
            position=start + offset,
            role=role,
            text=text,
            message=message,
        )
        for offset, (role, text, message) in enumerate(entries)
    )
    await db.flush()


async def list_memory_matches(
    db: AsyncSession, *, bot_id: UUID, memory_actor_ids: Sequence[str], query: str, limit: int
) -> Sequence[tuple[str, int, TranscriptRole, datetime, str]]:
    terms = func.websearch_to_tsquery(SEARCH_CONFIG, query)
    result = await db.execute(
        select(
            MemoryMessage.session_id,
            MemoryMessage.position,
            MemoryMessage.role,
            MemoryMessage.created_at,
            func.ts_headline(SEARCH_CONFIG, MemoryMessage.text, terms, HEADLINE_OPTIONS, type_=String()),
        )
        .where(
            MemoryMessage.bot_id == bot_id,
            MemoryMessage.memory_actor_id.in_(memory_actor_ids),
            MemoryMessage.search.bool_op("@@")(terms),
        )
        .order_by(func.ts_rank(MemoryMessage.search, terms).desc(), MemoryMessage.created_at.desc())
        .limit(limit),
    )
    return result.tuples().all()


async def list_memory_messages(
    db: AsyncSession, *, session_id: str, start: int, count: int
) -> Sequence[MemoryMessage]:
    result = await db.execute(
        select(MemoryMessage)
        .options(
            load_only(
                MemoryMessage.position,
                MemoryMessage.role,
                MemoryMessage.text,
                MemoryMessage.created_at,
            )
        )
        .where(MemoryMessage.session_id == session_id, MemoryMessage.position >= start)
        .order_by(MemoryMessage.position)
        .limit(count),
    )
    return result.scalars().all()


async def delete_memory_messages(db: AsyncSession, bot_id: UUID) -> None:
    await db.execute(delete(MemoryMessage).where(MemoryMessage.bot_id == bot_id))
    await db.flush()


async def list_visible_messages(
    *,
    db: AsyncSession,
    bot_id: UUID,
    memory_actor_ids: Sequence[str],
    search: str,
    conversation: str | None,
    before: UUID | None,
    limit: int,
) -> Sequence[MemoryMessage]:
    statement = (
        select(MemoryMessage)
        .options(
            load_only(
                MemoryMessage.id,
                MemoryMessage.session_id,
                MemoryMessage.position,
                MemoryMessage.role,
                MemoryMessage.text,
                MemoryMessage.created_at,
            )
        )
        .where(
            MemoryMessage.bot_id == bot_id,
            MemoryMessage.memory_actor_id.in_(memory_actor_ids),
            MemoryMessage.text != "",
        )
    )
    if search:
        statement = statement.where(
            MemoryMessage.search.bool_op("@@")(func.websearch_to_tsquery(SEARCH_CONFIG, search))
        )
    if conversation is not None:
        statement = statement.where(MemoryMessage.session_id == conversation)
    if before is not None:
        statement = statement.where(MemoryMessage.id < before)
    result = await db.execute(statement.order_by(MemoryMessage.id.desc()).limit(limit))
    return result.scalars().all()
