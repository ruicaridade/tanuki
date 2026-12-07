from datetime import timedelta
from typing import ClassVar

from tanuki.lib.clock import utc_now
from tanuki.lib.plugin import HookContext, Plugin, Schedule, hook
from tanuki.schema.events.tanuki import ScheduleFired

ARCHIVE_SCHEDULE = "archive"
ARCHIVE_BATCH = 500
ARCHIVE_BATCHES = 20


class ArchivePlugin(Plugin):
    name: ClassVar[str] = "archive"
    schedules: ClassVar[tuple[Schedule, ...]] = (Schedule(name=ARCHIVE_SCHEDULE, every=timedelta(hours=1)),)

    @hook(ScheduleFired, when=lambda event: event.name == ARCHIVE_SCHEDULE, attempts=1)
    async def archive_events(self, event: ScheduleFired, context: HookContext) -> None:
        storage = self.runtime.cold_storage
        store = self.runtime.event_store
        before = utc_now() - timedelta(days=self.runtime.settings.archive_after_days)

        if storage is None:
            return

        for _batch in range(ARCHIVE_BATCHES):
            archivable = await store.take_archivable(db=context.db, before=before, limit=ARCHIVE_BATCH)

            if not archivable:
                return

            await storage.archive(events=archivable)
            await store.forget(db=context.db, event_ids=[archived.id for archived in archivable])
