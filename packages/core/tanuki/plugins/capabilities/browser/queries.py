from uuid import UUID

from sqlalchemy import delete, exists, select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.plugins.capabilities.browser.models import BrowserSession


async def exists_browser_session(db: AsyncSession, session_id: str) -> bool:
    result = await db.execute(select(exists().where(BrowserSession.session_id == session_id)))
    return result.scalar_one()


async def get_browser_session(db: AsyncSession, session_id: str) -> BrowserSession:
    result = await db.execute(select(BrowserSession).where(BrowserSession.session_id == session_id))
    return result.scalar_one()


async def update_browser_session(db: AsyncSession, *, session_id: str, bot_id: UUID, browser_id: str) -> None:
    statement = insert(BrowserSession).values(session_id=session_id, bot_id=bot_id, browser_id=browser_id)
    await db.execute(
        statement.on_conflict_do_update(
            index_elements=[BrowserSession.session_id], set_={"browser_id": statement.excluded.browser_id}
        )
    )
    await db.flush()


async def delete_browser_sessions(db: AsyncSession, bot_id: UUID) -> None:
    await db.execute(delete(BrowserSession).where(BrowserSession.bot_id == bot_id))
    await db.flush()
