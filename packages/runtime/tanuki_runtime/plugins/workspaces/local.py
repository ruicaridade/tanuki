from abc import ABC, abstractmethod
from collections.abc import AsyncGenerator
from contextlib import AbstractAsyncContextManager, asynccontextmanager
from pathlib import Path
from typing import override

from pydantic_ai.workspaces import LocalWorkspaceBackend, WorkspaceBackend

from tanuki_runtime.directory import directory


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
