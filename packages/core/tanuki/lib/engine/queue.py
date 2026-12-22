from datetime import timedelta
from uuid import UUID

from dbos import DBOSClient, EnqueueOptions
from sqlalchemy import Connection
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.schema.hook import HookRun

RUN_HOOK = "tanuki.react.v2"
PARALLEL = "tanuki"
SERIAL = "tanuki-serial"
MATCHES = "tanuki-matches"
QUEUES = (PARALLEL, SERIAL, MATCHES)


class HookQueue:
    def __init__(self, client: DBOSClient) -> None:
        self.client = client

    async def enqueue(
        self,
        db: AsyncSession,
        event_id: UUID,
        run: HookRun,
        delay: timedelta | None,
        retry_id: UUID | None = None,
    ) -> None:
        options: EnqueueOptions = {
            "workflow_name": RUN_HOOK,
            "queue_name": run.queue,
            "workflow_id": f"{retry_id or event_id}:{run.hook}",
        }

        if run.partition is not None:
            options["queue_partition_key"] = run.partition

        if run.priority is not None:
            options["priority"] = run.priority

        if delay is not None:
            options["delay_seconds"] = delay.total_seconds()

        def enqueue(connection: Connection) -> None:
            self.client.enqueue_in_transaction(connection, options, str(event_id), run.hook)

        connection = await db.connection()
        await connection.run_sync(enqueue)

    async def signal(self, workflow_id: str, topic: str, key: str) -> None:
        await self.client.send_async(
            destination_id=workflow_id, message=topic, topic=topic, idempotency_key=key
        )
