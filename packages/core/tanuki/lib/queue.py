from datetime import timedelta
from uuid import UUID

from dbos import DBOSClient, EnqueueOptions
from sqlalchemy import Connection
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.schema.reaction import Reaction

REACT = "tanuki.react.v2"
REACTIONS = "tanuki"
SERIAL = "tanuki-serial"
MATCHES = "tanuki-matches"
QUEUES = (REACTIONS, SERIAL, MATCHES)


class ReactionQueue:
    def __init__(self, client: DBOSClient) -> None:
        self.client = client

    async def enqueue(
        self,
        db: AsyncSession,
        event_id: UUID,
        reaction: Reaction,
        delay: timedelta | None,
        retry_id: UUID | None = None,
    ) -> None:
        options: EnqueueOptions = {
            "workflow_name": REACT,
            "queue_name": reaction.queue,
            "workflow_id": f"{retry_id or event_id}:{reaction.hook}",
        }

        if reaction.partition is not None:
            options["queue_partition_key"] = reaction.partition

        if reaction.priority is not None:
            options["priority"] = reaction.priority

        if delay is not None:
            options["delay_seconds"] = delay.total_seconds()

        def enqueue(connection: Connection) -> None:
            self.client.enqueue_in_transaction(connection, options, str(event_id), reaction.hook)

        connection = await db.connection()
        await connection.run_sync(enqueue)

    async def signal(self, workflow_id: str, topic: str, key: str) -> None:
        await self.client.send_async(
            destination_id=workflow_id, message=topic, topic=topic, idempotency_key=key
        )
