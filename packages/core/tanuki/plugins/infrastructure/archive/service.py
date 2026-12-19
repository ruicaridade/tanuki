import asyncio
import gzip
from collections.abc import Sequence
from http import HTTPStatus
from itertools import batched
from typing import TYPE_CHECKING

from botocore.exceptions import BotoCoreError, ClientError

from tanuki.plugins.infrastructure.archive.errors import ArchiveError
from tanuki.schema.reaction import ArchivedEvent

if TYPE_CHECKING:
    from types_aiobotocore_s3 import S3Client


class EventArchive:
    def __init__(self, client: S3Client, bucket: str) -> None:
        self.client = client
        self.bucket = bucket

    async def archive(self, events: Sequence[ArchivedEvent]) -> None:
        for batch in batched(events, 16, strict=False):
            async with asyncio.TaskGroup() as group:
                for event in batch:
                    group.create_task(self._upload(event=event))

    async def _upload(self, event: ArchivedEvent) -> None:
        day = event.occurred_at.date().isoformat()
        body = gzip.compress(f"{event.model_dump_json()}\n".encode(), mtime=0)

        try:
            await self.client.put_object(
                Bucket=self.bucket,
                Key=f"events/date={day}/type={event.type}/{event.id.hex}.jsonl.gz",
                Body=body,
                ContentType="application/x-ndjson",
                ContentEncoding="gzip",
                IfNoneMatch="*",
            )
        except ClientError as error:
            if error.response["ResponseMetadata"]["HTTPStatusCode"] != HTTPStatus.PRECONDITION_FAILED:
                raise ArchiveError(reason=str(error)) from error
        except BotoCoreError as error:
            raise ArchiveError(reason=str(error)) from error
