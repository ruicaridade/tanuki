import re
from pathlib import Path
from typing import override
from uuid import uuid7

import anyio

from tanuki.lib.workspace import LocalDirectory
from tanuki.proto import WorkspaceBackend, WorkspaceProtocol

WORKSPACE_NAME = re.compile(r"[0-9a-f]{32}")


class LocalWorkspace(WorkspaceProtocol):
    def __init__(self, root: Path) -> None:
        self.root = root

    @override
    async def attach(self, workspace_id: str | None) -> WorkspaceBackend:
        name = (
            workspace_id
            if workspace_id is not None and WORKSPACE_NAME.fullmatch(workspace_id)
            else uuid7().hex
        )
        directory = anyio.Path(self.root) / name
        await directory.mkdir(parents=True, exist_ok=True)
        return LocalDirectory(path=Path(directory))

    @override
    def workspace_id(self, backend: WorkspaceBackend) -> str | None:
        return backend.path.name if isinstance(backend, LocalDirectory) else None

    @override
    def facts(self) -> list[str]:
        return [
            "Your shell and file tools work in a folder of your own on the machine Tanuki runs on, "
            "kept for this conversation.",
            "Commands run directly on that machine, not in a sandbox, with whatever tools it has installed.",
        ]
