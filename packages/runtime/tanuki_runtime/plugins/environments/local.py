from dataclasses import dataclass
from typing import override

from tanuki_protocol.turns import HarnessResult
from tanuki_runtime.app import Channel, EnvironmentPlugin, WorkerSettings
from tanuki_runtime.plugins.harnesses.base import HarnessPlugin


@dataclass(frozen=True, kw_only=True)
class LocalRuntime(EnvironmentPlugin):
    harness: HarnessPlugin

    @override
    def validate(self, settings: WorkerSettings) -> None:
        if settings.placement.environment != "local" or settings.harness != self.harness.name:
            raise ValueError("Worker registration does not match the local harness")
        if not self.harness.supports_workspace(placement=settings.placement):
            raise ValueError("Worker registration does not match the local workspace")

    @override
    async def execute(self, channel: Channel) -> HarnessResult:
        if channel.assignment.placement.environment != "local":
            raise ValueError("A local runtime cannot execute an AgentCore assignment")
        return await self.harness.run_monitored(channel=channel)
