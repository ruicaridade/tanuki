from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from datetime import timedelta
from typing import Annotated, ClassVar, override

from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession
from fastapi import Depends

from tanuki.lib.clock import utc_now
from tanuki.lib.context import PluginContext
from tanuki.lib.engine.hooks import HookContext, Schedule, hook
from tanuki.plugin.base import Plugin
from tanuki.plugin.resources import resource
from tanuki.plugins.infrastructure.archive.service import EventArchive
from tanuki.plugins.infrastructure.archive.settings import ArchiveSettings
from tanuki.schema.events.tanuki import ScheduleFired

ARCHIVE_SCHEDULE = "archive"
HOURLY = "0 0 * * * *"


ArchiveDep = Annotated[EventArchive, Depends(resource(kind=EventArchive))]


class S3ArchivePlugin(Plugin):
    name: ClassVar[str] = "archive"
    schedules: ClassVar[tuple[Schedule, ...]] = (Schedule(name=ARCHIVE_SCHEDULE, cron=HOURLY),)

    def __init__(self, bucket: str, settings: ArchiveSettings | None = None) -> None:
        self.bucket = bucket
        self.settings = settings or ArchiveSettings()

    @asynccontextmanager
    @override
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[EventArchive]:
        async with AioSession().create_client(
            "s3",
            region_name=self.settings.region,
            endpoint_url=self.settings.endpoint_url,
            config=AioConfig(connect_timeout=5, read_timeout=30),
        ) as client:
            yield EventArchive(client=client, bucket=self.bucket)

    @hook(
        ScheduleFired,
        name="archive_events",
        when=lambda event: event.name == ARCHIVE_SCHEDULE,
        partition=lambda _event: ARCHIVE_SCHEDULE,
    )
    async def archive_events(self, event: ScheduleFired, context: HookContext, archive: ArchiveDep) -> None:
        store = context.store
        before = utc_now() - timedelta(days=self.settings.after_days)

        for _batch in range(self.settings.batches):
            archivable = await store.take_archivable(
                db=context.db, before=before, limit=self.settings.batch_size
            )

            if not archivable:
                return

            await archive.archive(events=archivable)
            await store.forget(db=context.db, event_ids=[archived.id for archived in archivable])
