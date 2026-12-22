from typing import Literal
from uuid import UUID

from fastapi import APIRouter, Response, status

from tanuki.lib.dependencies import (
    CurrentUser,
)
from tanuki.lib.state import Database
from tanuki.plugins.automation.maintenance.dependencies import RepairsDep, ReportsDep
from tanuki.plugins.automation.maintenance.schema import RecoveryDetail, WorkflowHealthListItem

router = APIRouter(tags=["maintenance"])


@router.post("/{workflow_id}/recovery/{approval_id}/approve", status_code=status.HTTP_204_NO_CONTENT)
async def approve_repair(
    workflow_id: UUID, approval_id: UUID, user: CurrentUser, repairs: RepairsDep, db: Database
) -> Response:
    await repairs.approve(user=user, workflow_id=workflow_id, approval_id=approval_id)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.get("/{workflow_id}/recovery")
async def workflow_recovery(
    workflow_id: UUID, user: CurrentUser, reports: ReportsDep
) -> RecoveryDetail | None:
    return await reports.recovery(user=user, workflow_id=workflow_id)


@router.get("/health")
async def workflow_health(
    user: CurrentUser, reports: ReportsDep, days: Literal["7", "30"] = "7"
) -> list[WorkflowHealthListItem]:
    return await reports.health(user=user, days=int(days))
