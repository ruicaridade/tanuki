from collections.abc import AsyncGenerator, Callable
from contextlib import asynccontextmanager
from functools import partial
from typing import ClassVar, override

from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import SandboxPlugin
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.infrastructure.code_interpreter.remote import RemoteCommands
from tanuki.plugins.infrastructure.code_interpreter.service import (
    CodeInterpreterProvisioner,
    CodeInterpreterWorkspace,
)
from tanuki.plugins.infrastructure.code_interpreter.settings import CodeInterpreterSettings
from tanuki.proto import SupportsCommands
from tanuki.schema.workflow import WorkflowCodePolicy


class CodeInterpreterPlugin(SandboxPlugin):
    name: ClassVar[str] = "code_interpreter"
    workspace: Callable[[], CodeInterpreterWorkspace] | None = None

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
        if self.workflow_code is None or self.workflow_runtime_arn is not None:
            yield
            return

        identifier = await self._identifier(settings=self.settings)

        async with AioSession().create_client(
            "bedrock-agentcore", config=AioConfig(read_timeout=runtime.settings.turn_timeout)
        ) as client:
            self.workspace = partial(
                CodeInterpreterWorkspace, client=client, identifier=identifier, timeout=self.settings.timeout
            )
            try:
                yield
            finally:
                self.workspace = None

    @asynccontextmanager
    @override
    async def workflow_workspace(self) -> AsyncGenerator[SupportsCommands]:
        if self.workflow_runtime_arn is not None and self.workflow_code is not None:
            yield RemoteCommands(
                arn=self.workflow_runtime_arn, timeout_seconds=self.workflow_code.timeout_seconds
            )
            return

        if self.workspace is None:
            raise PluginRegistrationError("Workflow code execution is unavailable")

        workspace = self.workspace()
        try:
            yield workspace
        finally:
            await workspace.close()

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
