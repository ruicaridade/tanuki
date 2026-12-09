from uuid import UUID

from pydantic_ai.messages import ModelMessage
from sqlalchemy import exists, select
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.session import BotSession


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
    session = BotSession(id=session_id, bot_id=bot_id, memory_actor_id=memory_actor_id, context=[])
    db.add(session)
    await db.flush()
    await db.refresh(session)
    return session


async def update_session(
    db: AsyncSession,
    *,
    session: BotSession,
    context: list[ModelMessage],
    workspace_id: str | None,
) -> BotSession:
    session.context = context
    session.workspace_id = workspace_id
    await db.flush()
    return session
