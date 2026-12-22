from fastapi import APIRouter, Depends, Response, status
from fastapi.responses import RedirectResponse

from tanuki.lib.dependencies import Database, EditableBot, UsableBot, get_admin_user
from tanuki.plugins.integrations.slack.dependencies import SlackAppsDep, SlackWorkspacesDep
from tanuki.plugins.integrations.slack.schema import (
    SlackAppCreate,
    SlackAppDetail,
    SlackTeamId,
    SlackWorkspaceCreate,
    SlackWorkspaceDetail,
    SlackWorkspaceListItem,
)
from tanuki.schema.error import ErrorDetail


def management_router() -> APIRouter:
    router = APIRouter(tags=["slack"])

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
        grant: SlackWorkspaceCreate, workspaces: SlackWorkspacesDep, db: Database
    ) -> SlackWorkspaceDetail:
        workspace = await workspaces.grant(grant=grant)
        await db.commit()
        return SlackWorkspaceDetail.model_validate(workspace)

    @router.get(
        "/workspaces",
        dependencies=[Depends(get_admin_user)],
        responses={status.HTTP_403_FORBIDDEN: {"model": ErrorDetail}},
    )
    async def list_workspaces(workspaces: SlackWorkspacesDep, db: Database) -> list[SlackWorkspaceListItem]:
        found = await workspaces.list_all()
        await db.commit()
        return [SlackWorkspaceListItem.model_validate(workspace) for workspace in found]

    @router.delete(
        "/workspaces/{team_id}",
        status_code=status.HTTP_202_ACCEPTED,
        dependencies=[Depends(get_admin_user)],
        responses={
            status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
            status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        },
    )
    async def delete_workspace(
        team_id: SlackTeamId, workspaces: SlackWorkspacesDep, db: Database
    ) -> Response:
        await workspaces.request_removal(team_id=team_id)
        await db.commit()
        return Response(status_code=status.HTTP_204_NO_CONTENT)

    @router.get(
        "/bots/{name}/apps",
        responses={
            status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
            status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        },
    )
    async def list_apps(bot: UsableBot, apps: SlackAppsDep, db: Database) -> list[SlackAppDetail]:
        found = await apps.list_apps(bot=bot)
        await db.commit()
        return found

    @router.post(
        "/bots/{name}/apps",
        status_code=status.HTTP_202_ACCEPTED,
        responses={
            status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
            status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
            status.HTTP_503_SERVICE_UNAVAILABLE: {"model": ErrorDetail},
        },
    )
    async def connect_app(
        bot: EditableBot, connection: SlackAppCreate, apps: SlackAppsDep, db: Database
    ) -> SlackAppDetail:
        detail = await apps.connect_app(bot=bot, team_id=connection.team_id, reply=None)
        await db.commit()
        return detail

    return router


def create_router() -> APIRouter:
    router = management_router()

    @router.get(
        "/oauth/callback",
        response_class=RedirectResponse,
        status_code=status.HTTP_303_SEE_OTHER,
        responses={status.HTTP_400_BAD_REQUEST: {"model": ErrorDetail}},
    )
    async def finish_install(
        state: str,
        apps: SlackAppsDep,
        db: Database,
        code: str | None = None,
        error: str | None = None,
    ) -> RedirectResponse:
        messages_url = await apps.install_app(state=state, code=code, error=error)
        await db.commit()
        return RedirectResponse(url=messages_url, status_code=status.HTTP_303_SEE_OTHER)

    return router
