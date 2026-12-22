from typing import Annotated

from fastapi import Depends

from tanuki.lib.dependencies import AccessDep, BotRegistryDep
from tanuki.lib.state import Database, EventSinkDep
from tanuki.plugins.automation.maintenance.service import MaintenanceService
from tanuki.plugins.automation.workflows.dependencies import WorkflowDep


async def get_maintenance(
    db: Database, events: EventSinkDep, bots: BotRegistryDep, access: AccessDep, workflows: WorkflowDep
) -> MaintenanceService:
    return MaintenanceService(db=db, sink=events, bots=bots, access=access, workflows=workflows)


MaintenanceDep = Annotated[MaintenanceService, Depends(get_maintenance)]
