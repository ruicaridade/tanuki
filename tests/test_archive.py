import gzip
from unittest import IsolatedAsyncioTestCase
from unittest.mock import AsyncMock
from uuid import uuid7

from botocore.exceptions import ClientError

from tanuki.lib.clock import utc_now
from tanuki.plugins.infrastructure.archive.errors import ArchiveError
from tanuki.plugins.infrastructure.archive.service import EventArchive
from tanuki.schema.reaction import ArchivedEvent


def upload_error(status: int) -> ClientError:
    return ClientError(
        {
            "ResponseMetadata": {
                "RequestId": "test",
                "HostId": "test",
                "HTTPStatusCode": status,
                "HTTPHeaders": {},
                "RetryAttempts": 0,
            }
        },
        "PutObject",
    )


class ArchiveTests(IsolatedAsyncioTestCase):
    async def test_repeated_upload_reuses_a_conditional_object(self) -> None:
        client = AsyncMock()
        archive = EventArchive(client=client, bucket="archive")
        event = ArchivedEvent(
            id=uuid7(),
            type="test.record.written",
            key="unique",
            occurred_at=utc_now(),
            causation_id=None,
            correlation_id=uuid7(),
            hops=0,
            payload="{}",
        )
        await archive.archive(events=[event])
        client.put_object.side_effect = upload_error(status=412)
        await archive.archive(events=[event])

        first, retry = client.put_object.await_args_list
        self.assertEqual(first, retry)
        self.assertEqual(first.kwargs["IfNoneMatch"], "*")
        self.assertIn(event.id.hex, first.kwargs["Key"])
        self.assertEqual(ArchivedEvent.model_validate_json(gzip.decompress(first.kwargs["Body"])), event)

        client.put_object.side_effect = upload_error(status=503)
        with self.assertRaises(ExceptionGroup) as caught:
            await archive.archive(events=[event])
        self.assertIsInstance(caught.exception.exceptions[0], ArchiveError)
