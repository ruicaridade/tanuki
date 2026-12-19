from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.hook import FailureNotFoundError, RetryUnavailableError
from tanuki.lib.events import EventSink
from tanuki.lib.hooks import HookRegistry
from tanuki.lib.queue import TURN_HOOK
from tanuki.models.event import EventReaction
from tanuki.proto import ReactionRecoveryProtocol
from tanuki.queries import checkpoint as checkpoints
from tanuki.queries import event as records
from tanuki.schema.events.tanuki import HookFailed, HookFailureResolved, HookRetryRequested
from tanuki.schema.reaction import Reaction


class ReactionService(ReactionRecoveryProtocol):
    def __init__(self, db: AsyncSession, events: EventSink, hooks: HookRegistry) -> None:
        self.db = db
        self.events = events
        self.hooks = hooks

    @override
    async def failures(self, before: UUID | None, limit: int) -> list[HookFailed]:
        failed = await records.list_failed_reactions(db=self.db, before=before, limit=limit)
        return [HookFailed.model_validate(record.payload) for record in failed]

    @override
    async def retry(self, failure_id: UUID, user_id: UUID) -> HookRetryRequested:
        pending = await self._lock(failure_id=failure_id)

        if (
            pending.hook == TURN_HOOK
            or pending.operation_id is not None
            or self.hooks.resolve(name=pending.hook) is None
        ):
            raise RetryUnavailableError()

        request = HookRetryRequested(
            failure_id=failure_id,
            requested_by=user_id,
            causation_id=failure_id,
            correlation_id=pending.correlation_id,
        )
        await self.events.emit(event=request)
        await records.update_reaction_failure(
            db=self.db, event_id=pending.event_id, hook=pending.hook, failure_id=None
        )
        await self.events.store.queue.enqueue(
            db=self.db,
            event_id=pending.event_id,
            reaction=Reaction(hook=pending.hook, queue=pending.queue, partition=pending.partition),
            delay=None,
            retry_id=request.id,
        )
        return request

    @override
    async def resolve(self, failure_id: UUID, user_id: UUID) -> HookFailureResolved:
        pending = await self._lock(failure_id=failure_id)
        resolved = HookFailureResolved(
            failure_id=failure_id,
            resolved_by=user_id,
            causation_id=failure_id,
            correlation_id=pending.correlation_id,
        )
        await self.events.emit(event=resolved)
        if pending.hook == TURN_HOOK:
            await checkpoints.delete_checkpoints(db=self.db, request_id=pending.event_id)
        await records.delete_reaction(db=self.db, event_id=pending.event_id, hook=pending.hook)
        return resolved

    async def _lock(self, failure_id: UUID) -> EventReaction:
        pending = await records.find_failed_reaction(db=self.db, failure_id=failure_id)

        if pending is None:
            raise FailureNotFoundError()

        return pending
