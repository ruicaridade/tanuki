from datetime import datetime

from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.plugins.automation.schedules.schema import ScheduleTiming
from tanuki.plugins.automation.workflows.revisions import SavedWorkflow


def timing(workflow: SavedWorkflow) -> ScheduleTiming | None:
    if workflow.event_type != ScheduleTriggered.type:
        return None

    return ScheduleTiming.from_filter(event_filter=workflow.filter)


def recurs(workflow: SavedWorkflow) -> bool:
    timer = timing(workflow=workflow)
    return timer is not None and timer.cron is not None


def runs_again(workflow: SavedWorkflow, now: datetime) -> bool:
    timer = timing(workflow=workflow)
    if timer is None:
        return True

    return timer.cron is not None and (
        workflow.expires_at is None or timer.next_after(after=now) < workflow.expires_at
    )
