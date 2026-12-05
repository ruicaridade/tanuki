from typing import Annotated

from fastapi import APIRouter, Header, Request, Response, status
from fastapi.responses import JSONResponse, RedirectResponse

from tanuki.lib.database import Database
from tanuki.lib.dependencies import EventIntakeDep, SlackAppDep, SlackWorkspaceDep
from tanuki.schema.error import ErrorDetail
from tanuki.schema.slack import (
    SlackChallengeDetail,
    SlackEventCallback,
    SlackTeamId,
    SlackUrlVerification,
    SlackWorkspaceCreate,
    SlackWorkspaceDetail,
    SlackWorkspaceListItem,
)

router = APIRouter(prefix="/slack", tags=["slack"])


@router.put(
    "/workspaces",
    responses={
        status.HTTP_400_BAD_REQUEST: {"model": ErrorDetail},
        status.HTTP_503_SERVICE_UNAVAILABLE: {"model": ErrorDetail},
    },
)
async def grant_workspace(
    grant: SlackWorkspaceCreate, workspaces: SlackWorkspaceDep, db: Database
) -> SlackWorkspaceDetail:
    workspace = await workspaces.grant_workspace(grant=grant)
    await db.commit()
    return SlackWorkspaceDetail.model_validate(workspace)


@router.get("/workspaces")
async def list_workspaces(workspaces: SlackWorkspaceDep) -> list[SlackWorkspaceListItem]:
    return [
        SlackWorkspaceListItem.model_validate(workspace) for workspace in await workspaces.list_workspaces()
    ]


@router.delete(
    "/workspaces/{team_id}",
    status_code=status.HTTP_204_NO_CONTENT,
    responses={status.HTTP_404_NOT_FOUND: {"model": ErrorDetail}},
)
async def delete_workspace(team_id: SlackTeamId, workspaces: SlackWorkspaceDep, db: Database) -> Response:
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
    apps: SlackAppDep,
    db: Database,
    code: str | None = None,
    error: str | None = None,
) -> RedirectResponse:
    messages_url = await apps.install_app(state=state, code=code, error=error)
    await db.commit()
    return RedirectResponse(url=messages_url, status_code=status.HTTP_303_SEE_OTHER)


@router.post(
    "/events",
    responses={
        status.HTTP_400_BAD_REQUEST: {"model": ErrorDetail},
        status.HTTP_401_UNAUTHORIZED: {"model": ErrorDetail},
    },
)
async def receive_event(
    request: Request,
    *,
    apps: SlackAppDep,
    events: EventIntakeDep,
    db: Database,
    timestamp: Annotated[str | None, Header(alias="X-Slack-Request-Timestamp")] = None,
    signature: Annotated[str | None, Header(alias="X-Slack-Signature")] = None,
) -> Response:
    envelope = await apps.verify_event(body=await request.body(), timestamp=timestamp, signature=signature)

    if isinstance(envelope, SlackUrlVerification):
        return JSONResponse(content=SlackChallengeDetail(challenge=envelope.challenge).model_dump())

    if isinstance(envelope, SlackEventCallback):
        await events.record_slack_event(callback=envelope)
        await db.commit()

    return Response(status_code=status.HTTP_200_OK)
