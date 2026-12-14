from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import ClassVar, override

from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession
from pydantic_ai.workspaces import WorkspaceBackend

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import SandboxPlugin
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.code_interpreter.service import CodeInterpreterProvisioner, CodeInterpreterSandbox
from tanuki.plugins.code_interpreter.settings import CodeInterpreterSettings
from tanuki.proto import WorkspaceProtocol


class CodeInterpreterPlugin(SandboxPlugin):
    name: ClassVar[str] = "code_interpreter"
    backend: WorkspaceProtocol | None = None

    def __init__(self, internet: bool = False) -> None:
        self.internet = internet

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        settings = CodeInterpreterSettings()
        identifier = await self._identifier(settings=settings)

        async with AioSession().create_client(
            "bedrock-agentcore", config=AioConfig(read_timeout=runtime.settings.turn_timeout)
        ) as client:
            self.backend = CodeInterpreterSandbox(
                client=client, identifier=identifier, timeout=settings.timeout, internet=self.internet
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

    async def _identifier(self, settings: CodeInterpreterSettings) -> str:
        if not self.internet:
            return settings.identifier

        async with AioSession().create_client("bedrock-agentcore-control") as control:
            provisioner = CodeInterpreterProvisioner(
                client=control,
                ready_timeout=settings.ready_timeout,
                poll_interval=settings.ready_poll_interval,
            )
            return await provisioner.ensure_public(name=settings.public_name)

    def _started(self) -> WorkspaceProtocol:
        if self.backend is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return self.backend
