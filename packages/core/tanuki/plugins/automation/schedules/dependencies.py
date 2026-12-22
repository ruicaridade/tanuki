from typing import Annotated

from fastapi import Depends

from tanuki.lib.dependencies import AccessDep, SubscriptionDep
from tanuki.lib.state import Database, EventSinkDep, PluginContextDep
from tanuki.plugins.automation.schedules.proto import WorkflowScheduleProtocol
from tanuki.plugins.automation.schedules.service import WorkflowScheduleService


async def get_schedules(
    tanuki: PluginContextDep,
    db: Database,
    events: EventSinkDep,
    subscriptions: SubscriptionDep,
    access: AccessDep,
) -> WorkflowScheduleProtocol:
    return WorkflowScheduleService(
        review_timers="workflows" in tanuki.plugin_registry.plugins,
        scheduler=tanuki.scheduler,
        db=db,
        events=events,
        subscriptions=subscriptions,
        access=access,
    )


SchedulesDep = Annotated[WorkflowScheduleProtocol, Depends(get_schedules)]
