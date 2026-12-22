import asyncio
from collections.abc import Generator, Sequence
from contextlib import contextmanager
from datetime import timedelta
from uuid import UUID

from tanuki.errors.harness import HarnessRequestError
from tanuki.lib.clock import utc_now
from tanuki.plugins.harnesses.remote.errors import (
    WorkerConflictError,
    WorkerNotFoundError,
    WorkerRefusedError,
)
from tanuki.plugins.harnesses.remote.files import POLL_TIMEOUT
from tanuki.plugins.harnesses.remote.lease import SILENCE_LIMIT, Lease, Requirements, Worker
from tanuki.plugins.harnesses.remote.schema import RuntimePool, RuntimeProfile, WorkerDetail, WorkerState
from tanuki_protocol.runtime import Assignment, Registration

FORGET_AFTER = timedelta(hours=1)


class Dispatcher:
    def __init__(self, *, profile: RuntimeProfile, pools: Sequence[RuntimePool]) -> None:
        self.profile = profile
        self.pools = pools
        self._leases: dict[UUID, Lease] = {}
        self._workers: dict[UUID, Worker] = {}
        self._draining = False
        self._changed = asyncio.Event()

    @contextmanager
    def offer(self, execution: UUID, requirements: Requirements) -> Generator[Lease]:
        if not any(requirements.met_by(candidate=pool) for pool in self.pools):
            raise HarnessRequestError("No compatible worker pool")

        lease = Lease(requirements=requirements, changed=self._changed)
        self._leases[execution] = lease
        self._changed.set()

        try:
            yield lease
        finally:
            del self._leases[execution]
            lease.close()
            self._changed.set()

    async def claim(self, pool: RuntimePool, registration: Registration) -> Assignment | None:
        worker = self._register(pool=pool, registration=registration)

        try:
            async with asyncio.timeout(POLL_TIMEOUT):
                lease = await self._match(worker=worker)
        except TimeoutError:
            return None

        return await lease.assignment()

    def find_lease(self, execution: UUID) -> Lease | None:
        return self._leases.get(execution)

    def get_worker(self, identifier: UUID) -> Worker:
        worker = self._workers.get(identifier)

        if worker is None:
            raise WorkerNotFoundError()

        if worker.state == "revoked":
            raise WorkerConflictError()

        return worker

    def list_workers(self) -> list[WorkerDetail]:
        now = utc_now()
        active = {lease.worker: execution for execution, lease in self._leases.items()}

        return [
            WorkerDetail(
                worker=identifier,
                models=worker.registration.models,
                placement=worker.registration.placement,
                seen=worker.seen,
                online=now - worker.seen < timedelta(seconds=SILENCE_LIMIT),
                execution=active.get(worker),
                state=worker.state,
            )
            for identifier, worker in self._workers.items()
        ]

    def update_worker(self, worker: Worker, state: WorkerState) -> None:
        worker.state = state

        if state == "revoked":
            for lease in self._leases.values():
                if lease.worker is worker:
                    lease.close()

        self._changed.set()

    def settle_approval(self, approval_id: UUID) -> None:
        for lease in self._leases.values():
            if lease.approval is not None and lease.approval.identifier == approval_id:
                lease.approval.settled.set()

    async def drain(self) -> None:
        self._draining = True

        while any(self._must_finish(lease=lease) for lease in self._leases.values()):
            await self._wait_for_change()

    def _must_finish(self, lease: Lease) -> bool:
        resumes_later = self.profile.resumable and lease.approval is not None
        return lease.worker is not None and not resumes_later

    def _register(self, pool: RuntimePool, registration: Registration) -> Worker:
        if (
            registration.runtime != self.profile.name
            or registration.harness != self.profile.harness
            or not registration.models.issubset(pool.models)
            or registration.placement != pool.placement
        ):
            raise WorkerRefusedError()

        if registration.worker not in self._workers:
            self._forget_idle_workers()

        worker = self._workers.setdefault(registration.worker, Worker(registration=registration))

        if worker.registration != registration or self._is_busy(worker=worker):
            raise WorkerConflictError()

        worker.seen = utc_now()
        return worker

    def _forget_idle_workers(self) -> None:
        cutoff = utc_now() - FORGET_AFTER
        self._workers = {
            identifier: worker
            for identifier, worker in self._workers.items()
            if worker.seen >= cutoff or worker.state != "ready" or self._is_busy(worker=worker)
        }

    def _is_busy(self, worker: Worker) -> bool:
        return any(lease.worker is worker for lease in self._leases.values())

    async def _match(self, worker: Worker) -> Lease:
        while True:
            if worker.state == "revoked":
                raise WorkerRefusedError()

            if not self._draining and worker.state == "ready":
                for lease in self._leases.values():
                    if lease.worker is None and lease.requirements.met_by(candidate=worker.registration):
                        lease.claim(worker=worker)
                        return lease

            await self._wait_for_change()

    async def _wait_for_change(self) -> None:
        self._changed.clear()
        await self._changed.wait()
