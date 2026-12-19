from typing import Annotated
from uuid import UUID

from fastapi import APIRouter, Query

from tanuki.lib.dependencies import CurrentUser, Database, UsableBot
from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR, private_memory_actor
from tanuki.plugins.capabilities.memory import queries
from tanuki.plugins.capabilities.memory.schema import MemoryListItem

router = APIRouter(tags=["memory"])


@router.get("/bots/{name}/messages")
async def messages(
    *,
    user: CurrentUser,
    bot: UsableBot,
    db: Database,
    search: Annotated[str, Query(max_length=500)] = "",
    conversation: Annotated[str | None, Query(max_length=100)] = None,
    before: UUID | None = None,
) -> list[MemoryListItem]:
    rows = await queries.list_visible_messages(
        db=db,
        bot_id=bot.id,
        memory_actor_ids=[PUBLIC_MEMORY_ACTOR, private_memory_actor("api", user.actor_id)],
        search=search,
        conversation=conversation,
        before=before,
        limit=30,
    )
    return [
        MemoryListItem(
            id=row.id,
            conversation_id=row.session_id,
            position=row.position,
            role=row.role,
            text=row.text,
            occurred_at=row.created_at,
        )
        for row in rows
    ]
