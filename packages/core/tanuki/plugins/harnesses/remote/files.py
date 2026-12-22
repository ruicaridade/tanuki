import asyncio
from dataclasses import dataclass, field
from typing import override
from uuid import UUID, uuid7

from tanuki.errors.workspace import WorkspaceFileError
from tanuki.proto import WorkspaceFiles
from tanuki_protocol.runtime import FileOutcome, FileRequest

FILE_LIMIT = 100_000_000
ANSWER_TIMEOUT = 120
POLL_TIMEOUT = 15
UNANSWERED = "the worker didn't answer in time"
STOPPED = "the worker stopped"
OVERSIZED = "it's larger than {limit} bytes"


@dataclass(frozen=True, kw_only=True)
class Transfer:
    request: FileRequest
    content: bytes = b""
    answer: asyncio.Future[bytes] = field(default_factory=lambda: asyncio.get_running_loop().create_future())


class WorkerFiles(WorkspaceFiles):
    def __init__(self) -> None:
        self.replace = True
        self.closed = False
        self.lock = asyncio.Lock()
        self.transfer: Transfer | None = None
        self.requested = asyncio.Event()

    @override
    async def read(self, path: str, limit: int) -> bytes:
        limit = min(limit, FILE_LIMIT)
        content = await self._ask(
            transfer=Transfer(
                request=FileRequest(identifier=uuid7(), operation="read", path=path, limit=limit)
            )
        )

        if len(content) > limit:
            raise WorkspaceFileError(path=path, reason=OVERSIZED.format(limit=limit))

        return content

    @override
    async def write(self, path: str, data: bytes) -> None:
        if len(data) > FILE_LIMIT:
            raise WorkspaceFileError(path=path, reason=OVERSIZED.format(limit=FILE_LIMIT))

        await self._ask(
            transfer=Transfer(
                request=FileRequest(
                    identifier=uuid7(),
                    operation="write",
                    path=path,
                    limit=FILE_LIMIT,
                    replace=self.replace,
                ),
                content=data,
            )
        )

    async def next_request(self, outcome: FileOutcome | None) -> FileRequest | None:
        if outcome is not None:
            self._settle(outcome=outcome)

        try:
            async with asyncio.timeout(POLL_TIMEOUT):
                while self.transfer is None or self.transfer.answer.done():
                    self.requested.clear()
                    await self.requested.wait()
        except TimeoutError:
            return None

        return self.transfer.request

    def find(self, identifier: UUID) -> Transfer | None:
        transfer = self.transfer
        return transfer if transfer is not None and transfer.request.identifier == identifier else None

    def close(self) -> None:
        self.closed = True

        if self.transfer is not None and not self.transfer.answer.done():
            self.transfer.answer.set_exception(
                WorkspaceFileError(path=self.transfer.request.path, reason=STOPPED)
            )

    async def _ask(self, transfer: Transfer) -> bytes:
        path = transfer.request.path

        async with self.lock:
            if self.closed:
                raise WorkspaceFileError(path=path, reason=STOPPED)

            self.transfer = transfer
            self.requested.set()

            try:
                async with asyncio.timeout(ANSWER_TIMEOUT):
                    return await transfer.answer
            except TimeoutError as error:
                raise WorkspaceFileError(path=path, reason=UNANSWERED) from error
            finally:
                self.transfer = None

    def _settle(self, outcome: FileOutcome) -> None:
        transfer = self.find(identifier=outcome.identifier)

        if transfer is None or transfer.answer.done():
            return

        if outcome.error is not None:
            transfer.answer.set_exception(
                WorkspaceFileError(path=transfer.request.path, reason=outcome.error)
            )
        elif transfer.request.operation == "write":
            transfer.answer.set_result(b"")
