import gzip
from collections import defaultdict
from collections.abc import Sequence
from typing import TYPE_CHECKING, override
from uuid import uuid7

from botocore.exceptions import BotoCoreError, ClientError

from tanuki.errors.archive import ArchiveError
from tanuki.proto.event import ColdStorageProtocol
from tanuki.schema.invocation import ArchivedEvent

if TYPE_CHECKING:
    from types_aiobotocore_s3 import S3Client


class S3ColdStorage(ColdStorageProtocol):
    def __init__(self, client: S3Client, bucket: str) -> None:
        self.client = client
        self.bucket = bucket

    @override
    async def archive(self, events: Sequence[ArchivedEvent]) -> None:
        batches: defaultdict[tuple[str, str], list[ArchivedEvent]] = defaultdict(list)

        for event in events:
            batches[event.occurred_at.date().isoformat(), event.type].append(event)

        for (day, event_type), batch in batches.items():
            body = gzip.compress("".join(f"{event.model_dump_json()}\n" for event in batch).encode())

            try:
                await self.client.put_object(
                    Bucket=self.bucket,
                    Key=f"events/date={day}/type={event_type}/{uuid7().hex}.jsonl.gz",
                    Body=body,
                    ContentType="application/x-ndjson",
                    ContentEncoding="gzip",
                )
            except (BotoCoreError, ClientError) as error:
                raise ArchiveError(reason=str(error)) from error
