from datetime import timedelta
from typing import ClassVar

from tanuki.lib.clock import utc_now
from tanuki.lib.plugin import HookContext, Plugin, Schedule, hook
from tanuki.schema.events.tanuki import ScheduleFired

ARCHIVE_SCHEDULE = "archive"


class ArchivePlugin(Plugin):
    name: ClassVar[str] = "archive"
    schedules: ClassVar[tuple[Schedule, ...]] = (Schedule(name=ARCHIVE_SCHEDULE, every=timedelta(hours=1)),)

    @hook(ScheduleFired, when=lambda event: event.name == ARCHIVE_SCHEDULE, attempts=1)
    async def archive_events(self, event: ScheduleFired, context: HookContext) -> None:
        storage = self.runtime.archive
        store = self.runtime.event_store
        settings = self.runtime.settings
        before = utc_now() - timedelta(days=settings.archive_after_days)

        if storage is None:
            return

        for _batch in range(settings.archive_batches):
            archivable = await store.take_archivable(
                db=context.db, before=before, limit=settings.archive_batch_size
            )

            if not archivable:
                return

            await storage.archive(events=archivable)
            await store.forget(db=context.db, event_ids=[archived.id for archived in archivable])
