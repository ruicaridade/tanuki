from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import ClassVar, override

from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import SandboxPlugin
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.infrastructure.code_interpreter.remote import RemoteCommands
from tanuki.plugins.infrastructure.code_interpreter.service import (
    CodeInterpreterProvisioner,
    CodeInterpreterSandbox,
    CodeInterpreterWorkspace,
)
from tanuki.plugins.infrastructure.code_interpreter.settings import CodeInterpreterSettings
from tanuki.proto import WorkspaceBackend, WorkspaceProtocol
from tanuki.schema.workflow import WorkflowCodePolicy


class CodeInterpreterPlugin(SandboxPlugin):
    name: ClassVar[str] = "code_interpreter"
    backend: WorkspaceProtocol | None = None

    def __init__(
        self,
        internet: bool = False,
        *,
        workflow_code: bool | None = None,
        workflow_timeout_seconds: int = 30,
        workflow_runtime_arn: str | None = None,
    ) -> None:
        self.settings = CodeInterpreterSettings()
        self.workflow_runtime_arn = workflow_runtime_arn
        if workflow_runtime_arn is not None and internet:
            raise PluginRegistrationError("Remote workflows require an offline interpreter")
        if workflow_code is None:
            workflow_code = self.settings.workflow_code
        if workflow_code:
            self.workflow_code = WorkflowCodePolicy(
                isolation="isolated", network=internet, timeout_seconds=workflow_timeout_seconds
            )
        self.internet = internet

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        identifier = await self._identifier(settings=self.settings)

        async with AioSession().create_client(
            "bedrock-agentcore", config=AioConfig(read_timeout=runtime.settings.turn_timeout)
        ) as client:
            self.backend = CodeInterpreterSandbox(
                client=client, identifier=identifier, timeout=self.settings.timeout, internet=self.internet
            )

            try:
                yield
            finally:
                self.backend = None

    @override
    async def attach(self, workspace_id: str | None) -> WorkspaceBackend:
        return await self._started().attach(workspace_id=workspace_id)

    @asynccontextmanager
    @override
    async def workflow_workspace(self) -> AsyncGenerator[WorkspaceBackend]:
        if self.workflow_runtime_arn is not None and self.workflow_code is not None:
            yield RemoteCommands(
                arn=self.workflow_runtime_arn, timeout_seconds=self.workflow_code.timeout_seconds
            )
            return
        workspace = await self.attach(workspace_id=None)
        try:
            yield workspace
        finally:
            if isinstance(workspace, CodeInterpreterWorkspace):
                await workspace.close()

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
