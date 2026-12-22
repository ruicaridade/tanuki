import asyncio
import secrets
from collections.abc import Generator
from contextlib import contextmanager
from dataclasses import dataclass, field
from datetime import datetime
from uuid import UUID

from tanuki.errors.harness import HarnessRequestError, WorkerInterruptedError
from tanuki.lib.clock import utc_now
from tanuki.plugins.harnesses.remote.errors import LeaseBusyError, LeaseClosedError, WorkerConflictError
from tanuki.plugins.harnesses.remote.exchange import Call, Report
from tanuki.plugins.harnesses.remote.files import WorkerFiles
from tanuki.plugins.harnesses.remote.schema import RuntimePool, WorkerState
from tanuki.schema.mcp import McpRequest, McpResponse
from tanuki_protocol.isolation import IsolationPolicy
from tanuki_protocol.runtime import Assignment, Receipt, Registration, RuntimeEvent

INBOX_LIMIT = 32
SILENCE_LIMIT = 45


@dataclass(eq=False, kw_only=True)
class Worker:
    registration: Registration
    seen: datetime = field(default_factory=utc_now)
    state: WorkerState = "ready"


@dataclass(frozen=True, kw_only=True)
class Requirements:
    model: str
    policies: tuple[IsolationPolicy, ...]
    timeout: float

    @property
    def time_limit(self) -> float:
        limits = [policy.timeout_seconds for policy in self.policies if policy.timeout_seconds is not None]
        return min([self.timeout, *limits])

    def met_by(self, candidate: RuntimePool | Registration) -> bool:
        return self.model in candidate.models and all(
            candidate.placement.satisfies(policy=policy) for policy in self.policies
        )


@dataclass(frozen=True, eq=False, kw_only=True)
class Approval:
    identifier: UUID
    settled: asyncio.Event = field(default_factory=asyncio.Event)


class Lease:
    def __init__(self, *, requirements: Requirements, changed: asyncio.Event) -> None:
        self.requirements = requirements
        self.token = secrets.token_urlsafe(32)
        self.files = WorkerFiles()
        self.worker: Worker | None = None
        self.approval: Approval | None = None
        self.closed = False
        self._changed = changed
        self._claimed = asyncio.Event()
        self._assignment: asyncio.Future[Assignment | None] = asyncio.get_running_loop().create_future()
        self._inbox = asyncio.Queue[Report | Call](maxsize=INBOX_LIMIT)

    def claim(self, worker: Worker) -> None:
        self.worker = worker
        self._claimed.set()

    async def claimed(self) -> Worker:
        while self.worker is None:
            await self._claimed.wait()

        return self.worker

    def assign(self, assignment: Assignment) -> None:
        if self.closed:
            raise HarnessRequestError("Assignment revoked")

        if not self._assignment.done():
            self._assignment.set_result(assignment)

    async def assignment(self) -> Assignment:
        assignment = await self._assignment

        if assignment is None:
            raise WorkerConflictError()

        return assignment

    async def report(self, event: RuntimeEvent) -> Receipt:
        exchange = Report(message=event)
        self._deliver(exchange=exchange)
        return await exchange.reply

    async def call(self, request: McpRequest) -> McpResponse | None:
        exchange = Call(message=request)
        self._deliver(exchange=exchange)
        return await exchange.reply

    async def receive(self) -> Report | Call:
        try:
            async with asyncio.timeout(SILENCE_LIMIT):
                return await self._inbox.get()
        except TimeoutError as error:
            raise WorkerInterruptedError("Worker stopped responding") from error
        except asyncio.QueueShutDown as error:
            raise HarnessRequestError("Worker revoked") from error

    @contextmanager
    def pause(self, approval_id: UUID) -> Generator[asyncio.Event]:
        approval = Approval(identifier=approval_id)
        self.approval = approval
        self._changed.set()

        try:
            yield approval.settled
        finally:
            self.approval = None

    def close(self) -> None:
        self.closed = True
        self.files.close()

        if self.approval is not None:
            self.approval.settled.set()

        if not self._assignment.done():
            self._assignment.set_result(None)

        while not self._inbox.empty():
            self._inbox.get_nowait().refuse(error=LeaseClosedError())

        self._inbox.shutdown()

    def _deliver(self, exchange: Report | Call) -> None:
        try:
            self._inbox.put_nowait(exchange)
        except asyncio.QueueFull as error:
            raise LeaseBusyError() from error
