from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from datetime import timedelta
from typing import ClassVar, override

from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession

from tanuki.lib.clock import utc_now
from tanuki.lib.hooks import HookContext, Schedule, hook
from tanuki.lib.plugin import Plugin
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.infrastructure.archive.service import EventArchive
from tanuki.plugins.infrastructure.archive.settings import ArchiveSettings
from tanuki.schema.events.tanuki import ScheduleFired

ARCHIVE_SCHEDULE = "archive"
HOURLY = "0 0 * * * *"


class S3ArchivePlugin(Plugin):
    name: ClassVar[str] = "archive"
    schedules: ClassVar[tuple[Schedule, ...]] = (Schedule(name=ARCHIVE_SCHEDULE, cron=HOURLY),)

    storage: EventArchive | None = None

    def __init__(self, bucket: str, settings: ArchiveSettings | None = None) -> None:
        self.bucket = bucket
        self.settings = settings or ArchiveSettings()

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        async with AioSession().create_client(
            "s3",
            region_name=self.settings.region,
            endpoint_url=self.settings.endpoint_url,
            config=AioConfig(connect_timeout=5, read_timeout=30),
        ) as client:
            self.storage = EventArchive(client=client, bucket=self.bucket)
            try:
                yield
            finally:
                self.storage = None

    @hook(
        ScheduleFired,
        name="archive_events",
        when=lambda event: event.name == ARCHIVE_SCHEDULE,
        partition=lambda _event: ARCHIVE_SCHEDULE,
    )
    async def archive_events(self, event: ScheduleFired, context: HookContext) -> None:
        storage = self.storage
        store = context.store
        before = utc_now() - timedelta(days=self.settings.after_days)

        if storage is None:
            return

        for _batch in range(self.settings.batches):
            archivable = await store.take_archivable(
                db=context.db, before=before, limit=self.settings.batch_size
            )

            if not archivable:
                return

            await storage.archive(events=archivable)
            await store.forget(db=context.db, event_ids=[archived.id for archived in archivable])
