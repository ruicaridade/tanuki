from typing import Literal
from uuid import UUID

from fastapi import APIRouter, Response, status

from tanuki.lib.dependencies import (
    CurrentUser,
    EditableBot,
    IdentityDep,
)
from tanuki.lib.state import Database, PluginContextDep
from tanuki.plugins.automation.workflows.capabilities import capabilities
from tanuki.plugins.automation.workflows.dependencies import WorkflowDep
from tanuki.plugins.automation.workflows.schema import (
    NotificationListItem,
    RecoveryDetail,
    RevisionDetail,
    SimulationCreate,
    SimulationDetail,
    WorkflowCapabilities,
    WorkflowDetail,
    WorkflowHealthListItem,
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
async def workflows(user: CurrentUser, service: WorkflowDep) -> list[WorkflowDetail]:
    return await service.workflows(user=user)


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
    user: CurrentUser, bot: EditableBot, draft_id: UUID, service: WorkflowDep, db: Database
) -> Response:
    await service.discard(bot=bot, user=user, draft_id=draft_id)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.post("/{workflow_id}/recovery/{approval_id}/approve", status_code=status.HTTP_204_NO_CONTENT)
async def approve_repair(
    workflow_id: UUID, approval_id: UUID, user: CurrentUser, service: WorkflowDep, db: Database
) -> Response:
    await service.approve(user=user, workflow_id=workflow_id, approval_id=approval_id)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.get("/{workflow_id}/revisions")
async def workflow_revisions(
    workflow_id: UUID, user: CurrentUser, service: WorkflowDep
) -> list[RevisionDetail]:
    return await service.revisions(user=user, workflow_id=workflow_id)


@router.get("/{workflow_id}/recovery")
async def workflow_recovery(
    workflow_id: UUID, user: CurrentUser, service: WorkflowDep
) -> RecoveryDetail | None:
    return await service.recovery(user=user, workflow_id=workflow_id)


@router.get("/health")
async def workflow_health(
    user: CurrentUser, service: WorkflowDep, days: Literal["7", "30"] = "7"
) -> list[WorkflowHealthListItem]:
    return await service.health(user=user, days=int(days))


@router.get("/notifications")
@legacy_router.get("/notifications")
async def notifications(user: CurrentUser, service: WorkflowDep) -> list[NotificationListItem]:
    return await service.notifications(user=user)
