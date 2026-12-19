from typing import Annotated

from fastapi import Depends

from tanuki.lib.dependencies import AccessDep, SubscriptionDep
from tanuki.lib.state import CurrentRuntime, Database, EventSinkDep
from tanuki.plugins.automation.schedules.proto import WorkflowScheduleProtocol
from tanuki.plugins.automation.schedules.service import WorkflowScheduleService


async def get_schedules(
    runtime: CurrentRuntime,
    db: Database,
    events: EventSinkDep,
    subscriptions: SubscriptionDep,
    access: AccessDep,
) -> WorkflowScheduleProtocol:
    return WorkflowScheduleService(
        review_timers="workflows" in runtime.plugin_registry.plugins,
        scheduler=runtime.scheduler,
        db=db,
        events=events,
        subscriptions=subscriptions,
        access=access,
    )


SchedulesDep = Annotated[WorkflowScheduleProtocol, Depends(get_schedules)]
