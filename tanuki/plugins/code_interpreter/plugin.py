from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import ClassVar, override

from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession
from pydantic_ai.workspaces import WorkspaceBackend

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import SandboxPlugin
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.code_interpreter.service import CodeInterpreterSandbox
from tanuki.plugins.code_interpreter.settings import CodeInterpreterSettings


class CodeInterpreterPlugin(SandboxPlugin):
    name: ClassVar[str] = "code_interpreter"
    backend: CodeInterpreterSandbox | None = None

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        settings = CodeInterpreterSettings()

        async with AioSession().create_client(
            "bedrock-agentcore", config=AioConfig(read_timeout=runtime.settings.turn_timeout)
        ) as client:
            self.backend = CodeInterpreterSandbox(
                client=client, identifier=settings.identifier, timeout=settings.timeout
            )

            try:
                yield
            finally:
                self.backend = None

    @override
    async def attach(self, workspace_id: str | None) -> WorkspaceBackend:
        return await self._started().attach(workspace_id=workspace_id)

    @override
    def workspace_id(self, backend: WorkspaceBackend) -> str | None:
        return self._started().workspace_id(backend=backend)

    @override
    def facts(self) -> list[str]:
        return self._started().facts()

    def _started(self) -> CodeInterpreterSandbox:
        if self.backend is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return self.backend
