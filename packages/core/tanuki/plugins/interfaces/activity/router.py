from typing import Annotated
from uuid import UUID

from fastapi import APIRouter, Depends

from tanuki.lib.dependencies import (
    AccessDep,
    BotRegistryDep,
    CurrentUser,
)
from tanuki.lib.state import Database, PluginContextDep
from tanuki.plugins.interfaces.activity.proto import ActivityProtocol
from tanuki.plugins.interfaces.activity.schema import (
    EventListItem,
    TurnListItem,
    UsageDays,
    UsageDetail,
)
from tanuki.plugins.interfaces.activity.service import ActivityService

router = APIRouter(tags=["activity"])


async def get_activity(
    db: Database, tanuki: PluginContextDep, bots: BotRegistryDep, access: AccessDep
) -> ActivityProtocol:
    return ActivityService(db=db, plugins=tanuki.plugin_registry, bots=bots, access=access)


ActivityDep = Annotated[ActivityProtocol, Depends(get_activity)]


@router.get("/usage")
async def usage(
    user: CurrentUser, activity: ActivityDep, bot_id: UUID | None = None, days: UsageDays = 7
) -> UsageDetail:
    return await activity.usage(user=user, bot_id=bot_id, days=days)


@router.get("/turns")
async def turns(
    user: CurrentUser,
    activity: ActivityDep,
    bot_id: UUID | None = None,
    before: UUID | None = None,
    days: UsageDays | None = None,
) -> list[TurnListItem]:
    return await activity.turns(user=user, bot_id=bot_id, before=before, days=days)


@router.get("/events")
async def events(
    user: CurrentUser, activity: ActivityDep, bot_id: UUID | None = None, before: UUID | None = None
) -> list[EventListItem]:
    return await activity.events(user=user, bot_id=bot_id, before=before)
