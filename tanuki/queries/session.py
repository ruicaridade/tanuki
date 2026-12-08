from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from pydantic_ai.messages import ModelMessage
from sqlalchemy import String, exists, func, select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import load_only

from tanuki.models.session import BotSession, BotSessionMessage
from tanuki.schema.transcript import TranscriptRole

HEADLINE_OPTIONS = (
    "MaxFragments=2, MaxWords=30, MinWords=12, FragmentDelimiter=' … ', StartSel=**, StopSel=**"
)
SEARCH_CONFIG = "english"


async def exists_session(db: AsyncSession, session_id: str) -> bool:
    result = await db.execute(select(exists().where(BotSession.id == session_id)))
    return result.scalar_one()


async def get_session(db: AsyncSession, session_id: str, lock: bool) -> BotSession:
    statement = select(BotSession).where(BotSession.id == session_id)
    result = await db.execute(statement.with_for_update() if lock else statement)
    return result.scalar_one()


async def create_session(
    db: AsyncSession, *, session_id: str, bot_id: UUID, memory_actor_id: str
) -> BotSession:
    session = BotSession(
        id=session_id, bot_id=bot_id, memory_actor_id=memory_actor_id, context=[], message_count=0
    )
    db.add(session)
    await db.flush()
    await db.refresh(session)
    return session


async def update_session(
    db: AsyncSession,
    *,
    session: BotSession,
    context: list[ModelMessage],
    message_count: int,
    workspace_id: str | None,
    browser_id: str | None,
) -> BotSession:
    session.context = context
    session.message_count = message_count
    session.workspace_id = workspace_id
    session.browser_id = browser_id
    await db.flush()
    return session


async def create_session_messages(
    db: AsyncSession,
    *,
    session_id: str,
    start: int,
    entries: Sequence[tuple[TranscriptRole, str, ModelMessage]],
) -> None:
    db.add_all(
        BotSessionMessage(
            session_id=session_id, position=start + offset, role=role, text=text, message=message
        )
        for offset, (role, text, message) in enumerate(entries)
    )
    await db.flush()


async def list_session_matches(
    db: AsyncSession, *, bot_id: UUID, memory_actor_ids: Sequence[str], query: str, limit: int
) -> Sequence[tuple[str, int, TranscriptRole, datetime, str]]:
    terms = func.websearch_to_tsquery(SEARCH_CONFIG, query)
    result = await db.execute(
        select(
            BotSessionMessage.session_id,
            BotSessionMessage.position,
            BotSessionMessage.role,
            BotSessionMessage.created_at,
            func.ts_headline(SEARCH_CONFIG, BotSessionMessage.text, terms, HEADLINE_OPTIONS, type_=String()),
        )
        .join(BotSession, BotSession.id == BotSessionMessage.session_id)
        .where(
            BotSession.bot_id == bot_id,
            BotSession.memory_actor_id.in_(memory_actor_ids),
            BotSessionMessage.search.bool_op("@@")(terms),
        )
        .order_by(func.ts_rank(BotSessionMessage.search, terms).desc(), BotSessionMessage.created_at.desc())
        .limit(limit),
    )
    return result.tuples().all()


async def list_session_messages(
    db: AsyncSession, *, session_id: str, start: int, count: int
) -> Sequence[BotSessionMessage]:
    result = await db.execute(
        select(BotSessionMessage)
        .options(
            load_only(
                BotSessionMessage.position,
                BotSessionMessage.role,
                BotSessionMessage.text,
                BotSessionMessage.created_at,
            )
        )
        .where(BotSessionMessage.session_id == session_id, BotSessionMessage.position >= start)
        .order_by(BotSessionMessage.position)
        .limit(count),
    )
    return result.scalars().all()
