from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.session import BotSession
from tanuki.schema.harness import HarnessState


async def find_session(db: AsyncSession, session_id: str) -> BotSession | None:
    return await db.get(BotSession, session_id)


async def create_session(
    db: AsyncSession, *, session_id: str, bot_id: UUID, memory_actor_id: str
) -> BotSession:
    session = BotSession(id=session_id, bot_id=bot_id, memory_actor_id=memory_actor_id, context=None)
    db.add(session)
    await db.flush()
    await db.refresh(session)
    return session


async def update_session(
    db: AsyncSession,
    *,
    session: BotSession,
    context: HarnessState,
) -> BotSession:
    session.context = context
    await db.flush()
    return session
