from typing import Annotated

from fastapi import Depends

from tanuki.lib.dependencies import AccessDep, SubscriptionDep
from tanuki.lib.state import Database, EventSinkDep, PluginContextDep
from tanuki.plugins.automation.schedules.events import TimerReviewRequested
from tanuki.plugins.automation.schedules.service import WorkflowScheduleService


async def get_schedules(
    tanuki: PluginContextDep,
    db: Database,
    events: EventSinkDep,
    subscriptions: SubscriptionDep,
    access: AccessDep,
) -> WorkflowScheduleService:
    return WorkflowScheduleService(
        verify_timers=TimerReviewRequested in tanuki.plugin_registry.handled,
        scheduler=tanuki.scheduler,
        db=db,
        events=events,
        subscriptions=subscriptions,
        access=access,
    )


SchedulesDep = Annotated[WorkflowScheduleService, Depends(get_schedules)]
