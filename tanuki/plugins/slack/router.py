from typing import Annotated, Protocol

from fastapi import APIRouter, Depends, Response, status
from fastapi.responses import RedirectResponse
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.database import Database
from tanuki.lib.dependencies import CurrentBot, EventSinkDep
from tanuki.plugins.slack.proto import SlackAppProtocol, SlackWorkspaceProtocol
from tanuki.plugins.slack.schema import (
    SlackAppCreate,
    SlackAppDetail,
    SlackTeamId,
    SlackWorkspaceCreate,
    SlackWorkspaceDetail,
    SlackWorkspaceListItem,
)
from tanuki.plugins.slack.service import SlackService
from tanuki.proto.event import EventSinkProtocol
from tanuki.schema.error import ErrorDetail


class SlackServiceFactory(Protocol):
    def __call__(self, db: AsyncSession, events: EventSinkProtocol) -> SlackService: ...


def create_router(services: SlackServiceFactory) -> APIRouter:
    router = APIRouter(tags=["slack"])

    def get_workspaces(db: Database, sink: EventSinkDep) -> SlackWorkspaceProtocol:
        return services(db=db, events=sink)

    def get_apps(db: Database, sink: EventSinkDep) -> SlackAppProtocol:
        return services(db=db, events=sink)

    workspaces_dependency = Annotated[SlackWorkspaceProtocol, Depends(get_workspaces)]
    apps_dependency = Annotated[SlackAppProtocol, Depends(get_apps)]

    @router.put(
        "/workspaces",
        responses={
            status.HTTP_400_BAD_REQUEST: {"model": ErrorDetail},
            status.HTTP_503_SERVICE_UNAVAILABLE: {"model": ErrorDetail},
        },
    )
    async def grant_workspace(
        grant: SlackWorkspaceCreate, workspaces: workspaces_dependency, db: Database
    ) -> SlackWorkspaceDetail:
        workspace = await workspaces.grant_workspace(grant=grant)
        await db.commit()
        return SlackWorkspaceDetail.model_validate(workspace)

    @router.get("/workspaces")
    async def list_workspaces(workspaces: workspaces_dependency) -> list[SlackWorkspaceListItem]:
        return [
            SlackWorkspaceListItem.model_validate(workspace)
            for workspace in await workspaces.list_workspaces()
        ]

    @router.delete(
        "/workspaces/{team_id}",
        status_code=status.HTTP_204_NO_CONTENT,
        responses={status.HTTP_404_NOT_FOUND: {"model": ErrorDetail}},
    )
    async def delete_workspace(
        team_id: SlackTeamId, workspaces: workspaces_dependency, db: Database
    ) -> Response:
        workspace = await workspaces.get_workspace(team_id=team_id)
        await workspaces.delete_workspace(workspace=workspace)
        await db.commit()
        return Response(status_code=status.HTTP_204_NO_CONTENT)

    @router.get(
        "/oauth/callback",
        response_class=RedirectResponse,
        status_code=status.HTTP_303_SEE_OTHER,
        responses={status.HTTP_400_BAD_REQUEST: {"model": ErrorDetail}},
    )
    async def finish_install(
        state: str,
        apps: apps_dependency,
        db: Database,
        code: str | None = None,
        error: str | None = None,
    ) -> RedirectResponse:
        messages_url = await apps.install_app(state=state, code=code, error=error)
        await db.commit()
        return RedirectResponse(url=messages_url, status_code=status.HTTP_303_SEE_OTHER)

    @router.get("/bots/{name}/apps", responses={status.HTTP_404_NOT_FOUND: {"model": ErrorDetail}})
    async def list_apps(bot: CurrentBot, apps: apps_dependency) -> list[SlackAppDetail]:
        return await apps.list_apps(bot=bot)

    @router.post(
        "/bots/{name}/apps",
        responses={
            status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
            status.HTTP_503_SERVICE_UNAVAILABLE: {"model": ErrorDetail},
        },
    )
    async def connect_app(
        bot: CurrentBot, connection: SlackAppCreate, apps: apps_dependency, db: Database
    ) -> SlackAppDetail:
        detail = await apps.connect_app(bot=bot, team_id=connection.team_id)
        await db.commit()
        return detail

    return router
