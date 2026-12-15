from uuid import UUID

from fastapi import APIRouter, Response, status

from tanuki.lib.dependencies import (
    CurrentUser,
    EditableBot,
    IdentityDep,
)
from tanuki.lib.state import CurrentRuntime, Database
from tanuki.plugins.workflows.capabilities import capabilities
from tanuki.plugins.workflows.dependencies import WorkflowDep
from tanuki.plugins.workflows.schema import (
    NotificationListItem,
    WorkflowCapabilities,
    WorkflowCreate,
    WorkflowDetail,
)

router = APIRouter(tags=["workflows"])
legacy_router = APIRouter(include_in_schema=False)


@router.get("/capabilities")
@legacy_router.get("/workflows/capabilities")
async def available(
    user: CurrentUser, runtime: CurrentRuntime, identities: IdentityDep
) -> WorkflowCapabilities:
    return capabilities(registry=runtime.plugin_registry, admin=identities.is_admin(user=user))


@router.get("")
@legacy_router.get("/workflows")
async def workflows(user: CurrentUser, service: WorkflowDep) -> list[WorkflowDetail]:
    return await service.workflows(user=user)


@router.post("/bots/{name}", status_code=status.HTTP_201_CREATED)
@legacy_router.post("/bots/{name}/workflows", status_code=status.HTTP_201_CREATED)
async def save_workflow(
    user: CurrentUser, bot: EditableBot, draft: WorkflowCreate, service: WorkflowDep, db: Database
) -> WorkflowDetail:
    saved = await service.save(bot=bot, user=user, draft=draft)
    await db.commit()
    return saved


@router.delete("/bots/{name}/drafts/{draft_id}", status_code=status.HTTP_204_NO_CONTENT)
@legacy_router.delete("/bots/{name}/drafts/{draft_id}", status_code=status.HTTP_204_NO_CONTENT)
async def discard_draft(
    user: CurrentUser, bot: EditableBot, draft_id: UUID, service: WorkflowDep, db: Database
) -> Response:
    await service.discard(bot=bot, user=user, draft_id=draft_id)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.get("/notifications")
@legacy_router.get("/notifications")
async def notifications(user: CurrentUser, service: WorkflowDep) -> list[NotificationListItem]:
    return await service.notifications(user=user)
