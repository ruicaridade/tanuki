import asyncio
from abc import ABC, abstractmethod
from typing import ClassVar

from tanuki_protocol.isolation import Placement
from tanuki_protocol.turns import HarnessResult
from tanuki_runtime.app import Channel


class HarnessPlugin(ABC):
    name: ClassVar[str] = "pydantic-ai"

    def supports_workspace(self, placement: Placement) -> bool:
        return placement.workspace == "local"

    async def run_monitored(self, channel: Channel) -> HarnessResult:
        if not self.supports_workspace(placement=channel.assignment.placement):
            raise ValueError("Assignment does not match the harness workspace")

        async with asyncio.TaskGroup() as group:
            monitor = group.create_task(channel.monitor())
            result = await self.run(channel=channel)
            monitor.cancel()
        return result

    @abstractmethod
    async def run(self, channel: Channel) -> HarnessResult: ...


class PortableHarness(HarnessPlugin):
    pass
