from dataclasses import dataclass
from pathlib import Path
from typing import override

from tanuki.proto import WorkspaceBackend


@dataclass(frozen=True)
class LocalDirectory(WorkspaceBackend):
    path: Path

    @property
    @override
    def ref(self) -> None:
        return None

    @override
    async def working_dir(self) -> str:
        return str(self.path)


@dataclass(frozen=True, kw_only=True)
class WorkspaceRef:
    provider: str
    id: str


@dataclass(frozen=True, kw_only=True)
class CommandResult:
    exit_code: int
    stdout: str
    stderr: str
