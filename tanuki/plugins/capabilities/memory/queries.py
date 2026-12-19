from collections.abc import AsyncGenerator, Sequence
from datetime import datetime
from uuid import UUID

from pydantic import JsonValue
from sqlalchemy import ColumnElement, String, and_, delete, func, literal, select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import load_only

from tanuki.plugins.capabilities.memory.models import MemoryMessage, MemoryReaction
from tanuki.plugins.capabilities.memory.schema import TranscriptRole
from tanuki.plugins.capabilities.memory.snapshot import MemoryQuery, MessageRow, ReactionRow
from tanuki.schema.events.base import ReplyReaction

HEADLINE_OPTIONS = (
    "MaxFragments=2, MaxWords=30, MinWords=12, FragmentDelimiter=' … ', StartSel=**, StopSel=**"
)
SEARCH_CONFIG = "english"


def _visible(bot_id: UUID, memory_actor_ids: Sequence[str]) -> ColumnElement[bool]:
    return and_(MemoryMessage.bot_id == bot_id, MemoryMessage.memory_actor_id.in_(memory_actor_ids))


async def get_memory_message_count(
    db: AsyncSession, *, bot_id: UUID, memory_actor_ids: Sequence[str], session_id: str
) -> int:
    result = await db.execute(
        select(func.count())
        .select_from(MemoryMessage)
        .where(
            _visible(bot_id=bot_id, memory_actor_ids=memory_actor_ids),
            MemoryMessage.session_id == session_id,
        )
    )
    return result.scalar_one()


async def create_memory_reaction(db: AsyncSession, event: ReplyReaction) -> None:
    target = select(
        literal(event.id),
        MemoryMessage.id,
        literal(event.actor_id),
        literal(event.emoji),
        literal(event.added),
        literal(event.occurred_at),
    ).where(
        MemoryMessage.bot_id == event.bot_id,
        MemoryMessage.reply_to_request_id == event.request_id,
    )
    await db.execute(
        insert(MemoryReaction)
        .from_select(["id", "message_id", "actor_id", "emoji", "added", "occurred_at"], target)
        .on_conflict_do_nothing(index_elements=[MemoryReaction.id])
    )
    await db.flush()


async def list_memory_reactions(
    db: AsyncSession, *, message_ids: Sequence[UUID], limit: int
) -> Sequence[MemoryReaction]:
    recent = (
        select(
            MemoryReaction.id,
            func.row_number()
            .over(
                partition_by=MemoryReaction.message_id,
                order_by=(MemoryReaction.occurred_at.desc(), MemoryReaction.id.desc()),
            )
            .label("position"),
        )
        .where(MemoryReaction.message_id.in_(message_ids))
        .subquery()
    )
    result = await db.execute(
        select(MemoryReaction)
        .join(recent, recent.c.id == MemoryReaction.id)
        .where(recent.c.position <= limit)
        .order_by(MemoryReaction.occurred_at, MemoryReaction.id)
    )
    return result.scalars().all()


async def create_memory_messages(
    db: AsyncSession,
    *,
    session_id: str,
    bot_id: UUID,
    memory_actor_id: str,
    start: int,
    reply_to_request_id: UUID | None,
    entries: Sequence[tuple[TranscriptRole, str, JsonValue]],
) -> None:
    db.add_all(
        MemoryMessage(
            session_id=session_id,
            bot_id=bot_id,
            memory_actor_id=memory_actor_id,
            position=start + offset,
            reply_to_request_id=reply_to_request_id if offset == len(entries) - 1 else None,
            role=role,
            text=text,
            message=message,
        )
        for offset, (role, text, message) in enumerate(entries)
    )
    await db.flush()


async def list_memory_matches(
    db: AsyncSession, *, bot_id: UUID, memory_actor_ids: Sequence[str], query: str, limit: int
) -> Sequence[tuple[UUID, str, int, TranscriptRole, datetime, str]]:
    terms = func.websearch_to_tsquery(SEARCH_CONFIG, query)
    scope = _visible(bot_id=bot_id, memory_actor_ids=memory_actor_ids)
    transcript = select(MemoryMessage.id).where(scope, MemoryMessage.search.bool_op("@@")(terms))
    reacted = select(MemoryReaction.message_id).where(MemoryReaction.emoji == query.strip(":"))
    result = await db.execute(
        select(
            MemoryMessage.id,
            MemoryMessage.session_id,
            MemoryMessage.position,
            MemoryMessage.role,
            MemoryMessage.created_at,
            func.ts_headline(SEARCH_CONFIG, MemoryMessage.text, terms, HEADLINE_OPTIONS, type_=String()),
        )
        .where(
            scope,
            MemoryMessage.id.in_(transcript.union_all(reacted)),
        )
        .order_by(func.ts_rank(MemoryMessage.search, terms).desc(), MemoryMessage.created_at.desc())
        .limit(limit),
    )
    return result.tuples().all()


async def list_memory_messages(
    db: AsyncSession,
    *,
    bot_id: UUID,
    memory_actor_ids: Sequence[str],
    session_id: str,
    start: int,
    count: int,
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
        .where(
            _visible(bot_id=bot_id, memory_actor_ids=memory_actor_ids),
            MemoryMessage.session_id == session_id,
            MemoryMessage.position >= start,
        )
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
            _visible(bot_id=bot_id, memory_actor_ids=memory_actor_ids),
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


async def list_snapshot_rows(
    db: AsyncSession, *, bot_id: UUID, memory_actor_ids: Sequence[str], query: MemoryQuery
) -> AsyncGenerator[MessageRow | ReactionRow]:
    scope = _visible(bot_id=bot_id, memory_actor_ids=memory_actor_ids)
    if query.conversation_id is not None:
        scope &= MemoryMessage.session_id == query.conversation_id
    if query.since is not None:
        scope &= MemoryMessage.created_at >= query.since
    if query.before is not None:
        scope &= MemoryMessage.created_at < query.before

    messages = select(
        MemoryMessage.id,
        MemoryMessage.session_id.label("conversation_id"),
        MemoryMessage.position,
        MemoryMessage.role,
        MemoryMessage.text,
        MemoryMessage.created_at.label("occurred_at"),
    ).where(scope)
    reactions = (
        select(
            MemoryReaction.message_id,
            MemoryReaction.actor_id,
            MemoryReaction.emoji,
            MemoryReaction.added,
            MemoryReaction.occurred_at,
        )
        .join(MemoryMessage, MemoryMessage.id == MemoryReaction.message_id)
        .where(scope)
    )

    async for row in (await db.stream(messages.execution_options(yield_per=64))).mappings():
        yield MessageRow.model_validate(row)
    async for row in (await db.stream(reactions.execution_options(yield_per=64))).mappings():
        yield ReactionRow.model_validate(row)
