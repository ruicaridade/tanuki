from fastapi import APIRouter, status

from tanuki.lib.database import Database
from tanuki.lib.dependencies import CurrentBot, SlackAppDep
from tanuki.schema.error import ErrorDetail
from tanuki.schema.slack import SlackAppCreate, SlackAppDetail

router = APIRouter(prefix="/bots/{name}/slack", tags=["slack"])


@router.get("", responses={status.HTTP_404_NOT_FOUND: {"model": ErrorDetail}})
async def list_slack_apps(bot: CurrentBot, apps: SlackAppDep) -> list[SlackAppDetail]:
    return await apps.list_apps(bot=bot)


@router.post(
    "",
    responses={
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        status.HTTP_503_SERVICE_UNAVAILABLE: {"model": ErrorDetail},
    },
)
async def connect_slack_app(
    bot: CurrentBot, connection: SlackAppCreate, apps: SlackAppDep, db: Database
) -> SlackAppDetail:
    detail = await apps.connect_app(bot=bot, team_id=connection.team_id)
    await db.commit()
    return detail
