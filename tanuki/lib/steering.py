from collections.abc import Awaitable, Callable, Sequence
from dataclasses import dataclass
from typing import override

from pydantic_ai import RunContext
from pydantic_ai.capabilities import AbstractCapability
from pydantic_ai.capabilities.abstract import AgentNode, NodeResult

type Steer = Callable[[], Awaitable[Sequence[str]]]


@dataclass
class Steering(AbstractCapability[None]):
    steer: Steer

    @override
    async def after_node_run(
        self, ctx: RunContext[None], *, node: AgentNode[None], result: NodeResult[None]
    ) -> NodeResult[None]:
        texts = await self.steer()

        if texts:
            ctx.enqueue(*texts)

        return result
