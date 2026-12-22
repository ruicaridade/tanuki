from collections.abc import Awaitable, Callable, Generator
from contextlib import contextmanager
from typing import override

from tanuki.errors.workspace import WorkspaceFileError
from tanuki.proto import WorkspaceFiles

type PrepareWorkspace = Callable[[WorkspaceFiles], Awaitable[str | None]]


class TurnWorkspace(WorkspaceFiles):
    def __init__(self) -> None:
        self.files: WorkspaceFiles | None = None

    @contextmanager
    def attach(self, files: WorkspaceFiles) -> Generator[None]:
        self.files = files

        try:
            yield
        finally:
            self.files = None

    @override
    async def read(self, path: str, limit: int) -> bytes:
        return await self._attached(path=path).read(path=path, limit=limit)

    @override
    async def write(self, path: str, data: bytes) -> None:
        await self._attached(path=path).write(path=path, data=data)

    def _attached(self, path: str) -> WorkspaceFiles:
        if self.files is None:
            raise WorkspaceFileError(path=path, reason="no worker has opened it")

        return self.files
