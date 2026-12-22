from uuid import UUID

from fastapi import APIRouter, Response, status

from tanuki.lib.dependencies import (
    CurrentUser,
    EditableBot,
    IdentityDep,
)
from tanuki.lib.state import Database, PluginContextDep
from tanuki.plugins.automation.workflows.capabilities import capabilities
from tanuki.plugins.automation.workflows.dependencies import (
    WorkflowDep,
    WorkflowLibraryDep,
    WorkflowPublisherDep,
)
from tanuki.plugins.automation.workflows.schema import (
    NotificationListItem,
    RevisionDetail,
    SimulationCreate,
    SimulationDetail,
    WorkflowCapabilities,
    WorkflowDetail,
    WorkflowSave,
)
from tanuki.plugins.automation.workflows.simulation import simulate

router = APIRouter(tags=["workflows"])
legacy_router = APIRouter(include_in_schema=False)


@router.post("/simulate")
@legacy_router.post("/workflows/simulate")
async def simulate_workflow(user: CurrentUser, request: SimulationCreate) -> SimulationDetail:
    return simulate(request=request)


@router.get("/capabilities")
@legacy_router.get("/workflows/capabilities")
async def available(
    user: CurrentUser, tanuki: PluginContextDep, identities: IdentityDep
) -> WorkflowCapabilities:
    return capabilities(registry=tanuki.plugin_registry, admin=identities.is_admin(user=user))


@router.get("")
@legacy_router.get("/workflows")
async def workflows(user: CurrentUser, library: WorkflowLibraryDep) -> list[WorkflowDetail]:
    return await library.workflows(user=user)


@router.post("/bots/{name}", status_code=status.HTTP_201_CREATED)
@legacy_router.post("/bots/{name}/workflows", status_code=status.HTTP_201_CREATED)
async def save_workflow(
    user: CurrentUser, bot: EditableBot, draft: WorkflowSave, service: WorkflowDep, db: Database
) -> WorkflowDetail:
    saved = await service.save(bot=bot, user=user, draft=draft)
    await db.commit()
    return saved


@router.delete("/bots/{name}/drafts/{draft_id}", status_code=status.HTTP_204_NO_CONTENT)
@legacy_router.delete("/bots/{name}/drafts/{draft_id}", status_code=status.HTTP_204_NO_CONTENT)
async def discard_draft(
    user: CurrentUser, bot: EditableBot, draft_id: UUID, publisher: WorkflowPublisherDep, db: Database
) -> Response:
    await publisher.discard(bot=bot, user=user, draft_id=draft_id)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.get("/{workflow_id}/revisions")
async def workflow_revisions(
    workflow_id: UUID, user: CurrentUser, library: WorkflowLibraryDep
) -> list[RevisionDetail]:
    return await library.revisions(user=user, workflow_id=workflow_id)


@router.get("/notifications")
@legacy_router.get("/notifications")
async def notifications(user: CurrentUser, library: WorkflowLibraryDep) -> list[NotificationListItem]:
    return await library.notifications(user=user)
