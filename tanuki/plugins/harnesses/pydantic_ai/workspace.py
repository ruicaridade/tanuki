from collections.abc import AsyncGenerator, Mapping
from contextlib import asynccontextmanager
from dataclasses import dataclass
from typing import override

from pydantic_ai.workspaces import (
    CommandResult,
    SupportsCommands,
    WorkspaceBackend,
    WorkspaceCommand,
    WorkspaceError,
    WorkspaceRef,
    WorkspaceTimeoutError,
    WorkspaceUnavailableError,
)

from tanuki.errors import workspace
from tanuki.proto import SupportsCommands as CommandSource


@asynccontextmanager
async def _translate_errors() -> AsyncGenerator[None]:
    try:
        yield
    except workspace.WorkspaceTimeoutError as error:
        raise WorkspaceTimeoutError(str(error), stdout=error.stdout, stderr=error.stderr) from error
    except workspace.WorkspaceUnavailableError as error:
        raise WorkspaceUnavailableError(str(error)) from error
    except workspace.WorkspaceError as error:
        raise WorkspaceError(str(error)) from error


@dataclass(frozen=True)
class CommandBackend(WorkspaceBackend, SupportsCommands):
    backend: CommandSource

    @property
    @override
    def ref(self) -> WorkspaceRef | None:
        reference = self.backend.ref
        return WorkspaceRef(provider=reference.provider, id=reference.id) if reference is not None else None

    @override
    async def working_dir(self) -> str:
        async with _translate_errors():
            return await self.backend.working_dir()

    @override
    async def run(
        self,
        command: WorkspaceCommand,
        *,
        shell: bool = False,
        env: Mapping[str, str] | None = None,
        timeout: float | None = None,
    ) -> CommandResult:
        async with _translate_errors():
            result = await self.backend.run(command=command, shell=shell, env=env, timeout=timeout)
        return CommandResult(exit_code=result.exit_code, stdout=result.stdout, stderr=result.stderr)
