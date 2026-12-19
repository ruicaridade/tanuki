from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from pathlib import Path
from typing import override

from pydantic_ai.workspaces import LocalWorkspaceBackend

from tanuki_runtime.directory import directory
from tanuki_runtime.plugins.workspaces.base import WorkspacePlugin


class LocalWorkspace(WorkspacePlugin):
    kind = "local"

    def __init__(self, root: Path) -> None:
        self.root = root

    @asynccontextmanager
    @override
    async def open(self, session: str) -> AsyncGenerator[LocalWorkspaceBackend]:
        yield LocalWorkspaceBackend(working_dir=await directory(root=self.root, session=session))
