from collections.abc import Awaitable, Callable
from contextvars import ContextVar
from uuid import UUID, uuid4

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.hook import ReplayConflictError, UncertainOperationError
from tanuki.lib.control import TurnControl
from tanuki.queries import checkpoint as checkpoints

type Commit = Callable[[], Awaitable[None]]
OPERATION: ContextVar[UUID | None] = ContextVar("operation", default=None)


class TurnJournal:
    def __init__(self, db: AsyncSession, request_id: UUID, commit: Commit) -> None:
        self.db = db
        self.control: TurnControl | None = None
        self.request_id = request_id
        self.commit = commit
        self.recorded: dict[str, str] = {}
        self.position = 0
        self.before_commit: Commit | None = None

    async def load(self) -> None:
        for row in await checkpoints.list_checkpoints(db=self.db, request_id=self.request_id):
            if row.result is None:
                raise UncertainOperationError(row.step)

            self.recorded[row.step] = row.result

    def next_step(self, name: str) -> str:
        self.position += 1
        step = f"{self.position}:{name}"
        if self.position <= len(self.recorded) and step not in self.recorded:
            raise ReplayConflictError(step)
        return step

    def check_replay(self) -> None:
        if self.position < len(self.recorded):
            raise ReplayConflictError("turn ended before all saved steps were replayed")

    async def _persist(self) -> None:
        if self.before_commit is not None:
            await self.before_commit()
        await self.commit()

    async def save(self, step: str, result: str) -> None:
        await checkpoints.create_checkpoint(db=self.db, request_id=self.request_id, step=step, result=result)
        await self._persist()

    async def reserve(self, step: str) -> UUID:
        operation_id = uuid4()
        await checkpoints.create_checkpoint(
            db=self.db, request_id=self.request_id, step=step, result=None, operation_id=operation_id
        )
        await self._persist()
        return operation_id

    async def finish(self, step: str, result: str) -> None:
        await checkpoints.update_checkpoint(db=self.db, request_id=self.request_id, step=step, result=result)
        await self._persist()
