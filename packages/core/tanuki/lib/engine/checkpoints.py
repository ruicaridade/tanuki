from collections.abc import Awaitable, Callable
from contextvars import ContextVar
from dataclasses import dataclass
from uuid import UUID, uuid4

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.hook import ReplayConflictError, UncertainOperationError
from tanuki.queries import checkpoint as checkpoints
from tanuki.queries import control

type Commit = Callable[[], Awaitable[None]]
OPERATION: ContextVar[UUID | None] = ContextVar("operation", default=None)


@dataclass(frozen=True, kw_only=True)
class JournalMark:
    position: int
    pending: tuple[str, ...]


class Journal:
    def __init__(self, db: AsyncSession, request_id: UUID, commit: Commit) -> None:
        self.db = db
        self.request_id = request_id
        self.commit = commit
        self.recorded: dict[str, str] = {}
        self.position = 0
        self.steps: set[str] = set()
        self.pending: list[str] = []

    async def load(self) -> None:
        for row in await checkpoints.list_checkpoints(db=self.db, request_id=self.request_id):
            if row.result is None:
                raise UncertainOperationError(row.step)

            self.recorded[row.step] = row.result

        approvals = await control.list_approval_steps(db=self.db, request_id=self.request_id)
        self.steps = {*self.recorded, *approvals}

    def resume(self, position: int) -> None:
        ordered = sorted((int(step.partition(":")[0]), step) for step in self.steps)
        self.pending = [step for index, step in ordered if index > position]
        self.position = max(position, *(index for index, _ in ordered))

    def mark(self) -> JournalMark:
        return JournalMark(position=self.position, pending=tuple(self.pending))

    def rewind(self, mark: JournalMark) -> None:
        self.position = mark.position
        self.pending = [*mark.pending]

    def replay(self, name: str) -> str | None:
        step = next((step for step in self.pending if step.partition(":")[2] == name), None)
        if step is not None:
            self.pending.remove(step)
        return step

    def next_step(self, name: str) -> str:
        if (pending := self.replay(name=name)) is not None:
            return pending

        self.position += 1
        step = f"{self.position}:{name}"
        if self.position <= len(self.recorded) and step not in self.recorded:
            raise ReplayConflictError(step)
        return step

    def check_replay(self) -> None:
        if self.position < len(self.recorded):
            raise ReplayConflictError("turn ended before all saved steps were replayed")

    async def save(self, step: str, result: str) -> None:
        await checkpoints.create_checkpoint(db=self.db, request_id=self.request_id, step=step, result=result)
        await self.commit()

    async def reserve(self, step: str) -> UUID:
        operation_id = uuid4()
        await checkpoints.create_checkpoint(
            db=self.db, request_id=self.request_id, step=step, result=None, operation_id=operation_id
        )
        await self.commit()
        return operation_id

    async def finish(self, step: str, result: str) -> None:
        await checkpoints.update_checkpoint(db=self.db, request_id=self.request_id, step=step, result=result)
        await self.commit()
