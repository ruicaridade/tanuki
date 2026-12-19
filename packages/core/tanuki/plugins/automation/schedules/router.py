from uuid import UUID

from fastapi import APIRouter, Depends, status

from tanuki.lib.dependencies import CurrentUser, Database, EditableBot
from tanuki.lib.dependencies import get_current_user as authenticate
from tanuki.plugins.automation.schedules.dependencies import SchedulesDep
from tanuki.plugins.automation.schedules.schema import ScheduleCreate, ScheduleDetail, ScheduleRunDetail
from tanuki.schema.error import ErrorDetail

router = APIRouter(
    prefix="/bots/{name}",
    tags=["schedules"],
    dependencies=[Depends(authenticate)],
    responses={
        status.HTTP_401_UNAUTHORIZED: {"model": ErrorDetail},
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
    },
)


@router.post("", status_code=status.HTTP_201_CREATED)
async def create_schedule(
    bot: EditableBot, draft: ScheduleCreate, user: CurrentUser, schedules: SchedulesDep, db: Database
) -> ScheduleDetail:
    created = await schedules.create(bot=bot, draft=draft, actor_id=user.actor_id, user_id=user.id)
    await db.commit()
    return created


@router.post("/{subscription_id}/runs", status_code=status.HTTP_202_ACCEPTED)
async def run_schedule(
    bot: EditableBot, subscription_id: UUID, schedules: SchedulesDep, db: Database
) -> ScheduleRunDetail:
    run = await schedules.run_now(bot=bot, subscription_id=subscription_id)
    await db.commit()
    return run
