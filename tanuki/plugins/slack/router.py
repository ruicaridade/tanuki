from typing import Annotated, Protocol

from fastapi import APIRouter, Depends, Response, status
from fastapi.responses import RedirectResponse
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.database import Database
from tanuki.lib.dependencies import EditableBot, EventSinkDep, UsableBot, get_admin_user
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
from tanuki.schema.error import ErrorDetail
from tanuki.services.events import EventSink


class SlackServiceFactory(Protocol):
    def __call__(self, db: AsyncSession, events: EventSink) -> SlackService: ...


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
        dependencies=[Depends(get_admin_user)],
        responses={
            status.HTTP_400_BAD_REQUEST: {"model": ErrorDetail},
            status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
            status.HTTP_503_SERVICE_UNAVAILABLE: {"model": ErrorDetail},
        },
    )
    async def grant_workspace(
        grant: SlackWorkspaceCreate, workspaces: workspaces_dependency, db: Database
    ) -> SlackWorkspaceDetail:
        workspace = await workspaces.grant_workspace(grant=grant)
        await db.commit()
        return SlackWorkspaceDetail.model_validate(workspace)

    @router.get(
        "/workspaces",
        dependencies=[Depends(get_admin_user)],
        responses={status.HTTP_403_FORBIDDEN: {"model": ErrorDetail}},
    )
    async def list_workspaces(
        workspaces: workspaces_dependency, db: Database
    ) -> list[SlackWorkspaceListItem]:
        found = await workspaces.list_workspaces()
        await db.commit()
        return [SlackWorkspaceListItem.model_validate(workspace) for workspace in found]

    @router.delete(
        "/workspaces/{team_id}",
        status_code=status.HTTP_204_NO_CONTENT,
        dependencies=[Depends(get_admin_user)],
        responses={
            status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
            status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        },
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

    @router.get(
        "/bots/{name}/apps",
        responses={
            status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
            status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        },
    )
    async def list_apps(bot: UsableBot, apps: apps_dependency, db: Database) -> list[SlackAppDetail]:
        found = await apps.list_apps(bot=bot)
        await db.commit()
        return found

    @router.post(
        "/bots/{name}/apps",
        responses={
            status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
            status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
            status.HTTP_503_SERVICE_UNAVAILABLE: {"model": ErrorDetail},
        },
    )
    async def connect_app(
        bot: EditableBot, connection: SlackAppCreate, apps: apps_dependency, db: Database
    ) -> SlackAppDetail:
        detail = await apps.connect_app(bot=bot, team_id=connection.team_id)
        await db.commit()
        return detail

    return router
