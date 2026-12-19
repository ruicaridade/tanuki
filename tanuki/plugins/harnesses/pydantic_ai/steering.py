from dataclasses import dataclass
from typing import override

from pydantic_ai import RunContext
from pydantic_ai.capabilities import AbstractCapability
from pydantic_ai.capabilities.abstract import AgentNode, NodeResult

from tanuki.lib.checkpoints import OPERATION
from tanuki.lib.steering import Steer


@dataclass
class Steering(AbstractCapability[None]):
    steer: Steer

    @override
    async def after_node_run(
        self, ctx: RunContext[None], *, node: AgentNode[None], result: NodeResult[None]
    ) -> NodeResult[None]:
        if OPERATION.get() is not None:
            return result

        texts = await self.steer()
        if texts:
            ctx.enqueue(*texts)

        return result
