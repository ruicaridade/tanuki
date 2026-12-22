from collections.abc import Sequence

from dbos import DBOSClient

from tanuki.errors.hook import HookRegistrationError
from tanuki.lib.engine.hooks import Schedule

FIRE = "tanuki.fire"


class CronScheduler:
    def __init__(self, client: DBOSClient) -> None:
        self.client = client

    async def reconcile(self, schedules: Sequence[Schedule], prefix: str | None = None) -> None:
        names = {schedule.name for schedule in schedules}
        if len(names) != len(schedules):
            raise HookRegistrationError("duplicate schedule name")

        if prefix is not None and any(not name.startswith(prefix) for name in names):
            raise HookRegistrationError(f"schedule outside {prefix!r}")

        existing = await self.client.list_schedules_async(workflow_name=FIRE, schedule_name_prefix=prefix)
        if schedules:
            await self.client.apply_schedules_async(
                schedules=[
                    {
                        "schedule_name": schedule.name,
                        "workflow_name": FIRE,
                        "schedule": schedule.cron,
                        "cron_timezone": schedule.timezone,
                        "context": schedule.name,
                    }
                    for schedule in schedules
                ]
            )

        for entry in existing:
            name = entry["schedule_name"]
            if name not in names and (prefix is None or name.startswith(prefix)):
                await self.remove(name=name)

    async def remove(self, name: str) -> None:
        await self.client.delete_schedule_async(name=name)
