from abc import ABC, abstractmethod
from collections.abc import AsyncGenerator
from contextlib import AbstractAsyncContextManager, asynccontextmanager
from hashlib import sha256
from pathlib import Path
from typing import override

import anyio
from pydantic_ai.workspaces import LocalWorkspaceBackend, WorkspaceBackend


async def directory(root: Path, session: str) -> Path:
    folder = anyio.Path(root) / sha256(session.encode()).hexdigest()
    await folder.mkdir(parents=True, exist_ok=True, mode=0o700)
    if await folder.is_symlink():
        raise ValueError("Invalid workspace")
    return Path(folder)


class WorkspacePlugin(ABC):
    @abstractmethod
    def open(self, session: str) -> AbstractAsyncContextManager[WorkspaceBackend]: ...


class LocalWorkspace(WorkspacePlugin):
    def __init__(self, root: Path) -> None:
        self.root = root

    @asynccontextmanager
    @override
    async def open(self, session: str) -> AsyncGenerator[WorkspaceBackend]:
        yield LocalWorkspaceBackend(working_dir=await directory(root=self.root, session=session))
