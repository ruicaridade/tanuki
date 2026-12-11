from uuid import UUID

from pydantic_ai.messages import ModelMessage
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.session import BotSession


async def find_session(db: AsyncSession, session_id: str) -> BotSession | None:
    return await db.get(BotSession, session_id)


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


async def update_workspace(db: AsyncSession, session: BotSession, workspace_id: str) -> None:
    session.workspace_id = workspace_id
    await db.flush()
