from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.hook import FailureNotFoundError, RetryUnavailableError
from tanuki.lib.engine.events import EventSink
from tanuki.lib.engine.hooks import HookRegistry
from tanuki.models.event import PendingHook
from tanuki.queries import checkpoint as checkpoints
from tanuki.queries import event as records
from tanuki.schema.events.tanuki import HookFailed, HookFailureResolved, HookRetryRequested
from tanuki.schema.hook import HookRun


class FailedHookService:
    def __init__(self, db: AsyncSession, events: EventSink, hooks: HookRegistry) -> None:
        self.db = db
        self.events = events
        self.hooks = hooks

    async def failures(self, before: UUID | None, limit: int) -> list[HookFailed]:
        failed = await records.list_failed_hooks(db=self.db, before=before, limit=limit)
        return [HookFailed.model_validate(record.payload) for record in failed]

    async def retry(self, failure_id: UUID, user_id: UUID) -> HookRetryRequested:
        pending = await self._lock(failure_id=failure_id)

        hook = self.hooks.resolve(name=pending.hook)

        if hook is None or hook.checkpointed or pending.operation_id is not None:
            raise RetryUnavailableError()

        request = HookRetryRequested(
            failure_id=failure_id,
            requested_by=user_id,
            causation_id=failure_id,
            correlation_id=pending.correlation_id,
        )
        await self.events.emit(event=request)
        await records.update_pending_hook_failure(
            db=self.db, event_id=pending.event_id, hook=pending.hook, failure_id=None
        )
        await self.events.store.redeliver(
            db=self.db,
            event_id=pending.event_id,
            run=HookRun(hook=pending.hook, queue=pending.queue, partition=pending.partition),
            retry_id=request.id,
        )
        return request

    async def resolve(self, failure_id: UUID, user_id: UUID) -> HookFailureResolved:
        pending = await self._lock(failure_id=failure_id)
        resolved = HookFailureResolved(
            failure_id=failure_id,
            resolved_by=user_id,
            causation_id=failure_id,
            correlation_id=pending.correlation_id,
        )
        await self.events.emit(event=resolved)
        hook = self.hooks.resolve(name=pending.hook)
        if hook is not None and hook.checkpointed:
            await checkpoints.delete_checkpoints(db=self.db, request_id=pending.event_id)
        await records.delete_pending_hook(db=self.db, event_id=pending.event_id, hook=pending.hook)
        return resolved

    async def _lock(self, failure_id: UUID) -> PendingHook:
        pending = await records.find_failed_hook(db=self.db, failure_id=failure_id)

        if pending is None:
            raise FailureNotFoundError()

        return pending
