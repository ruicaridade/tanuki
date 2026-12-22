from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import ClassVar, override

from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.context import PluginContext
from tanuki.plugin.roles import SandboxPlugin
from tanuki.plugins.infrastructure.code_interpreter.remote import RemoteCommands
from tanuki.plugins.infrastructure.code_interpreter.service import (
    CodeInterpreterProvisioner,
    CodeInterpreterWorkspaces,
)
from tanuki.plugins.infrastructure.code_interpreter.settings import CodeInterpreterSettings
from tanuki.proto import SupportsCommands
from tanuki.schema.workflow import WorkflowCodePolicy


class CodeInterpreterPlugin(SandboxPlugin):
    name: ClassVar[str] = "code_interpreter"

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
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[CodeInterpreterWorkspaces | None]:
        if self.workflow_code is None or self.workflow_runtime_arn is not None:
            yield None
            return

        identifier = await self._identifier(settings=self.settings)

        async with AioSession().create_client(
            "bedrock-agentcore", config=AioConfig(read_timeout=tanuki.settings.turn_timeout)
        ) as client:
            yield CodeInterpreterWorkspaces(
                client=client, identifier=identifier, timeout=self.settings.timeout
            )

    @asynccontextmanager
    @override
    async def workflow_workspace(self) -> AsyncGenerator[SupportsCommands]:
        if self.workflow_runtime_arn is not None and self.workflow_code is not None:
            yield RemoteCommands(
                arn=self.workflow_runtime_arn, timeout_seconds=self.workflow_code.timeout_seconds
            )
            return

        async with self.tanuki.resources.get(kind=CodeInterpreterWorkspaces).open() as workspace:
            yield workspace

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
