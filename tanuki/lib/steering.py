from collections.abc import Awaitable, Callable, Sequence
from dataclasses import dataclass
from typing import override
from uuid import UUID

from pydantic_ai import RunContext
from pydantic_ai.capabilities import AbstractCapability
from pydantic_ai.capabilities.abstract import AgentNode, NodeResult

from tanuki.lib.checkpoints import OPERATION, TurnJournal
from tanuki.schema.checkpoint import SteeringDecision

type Steer = Callable[[], Awaitable[Sequence[str]]]


@dataclass
class Steering(AbstractCapability[None]):
    steer: Steer
    journal: TurnJournal
    participants: list[UUID | None]

    @override
    async def after_node_run(
        self, ctx: RunContext[None], *, node: AgentNode[None], result: NodeResult[None]
    ) -> NodeResult[None]:
        if OPERATION.get() is not None:
            return result

        step = self.journal.next_step(name="steering")
        saved = self.journal.recorded.get(step)

        if saved is None:
            texts = await self.steer()
            decision = SteeringDecision(texts=list(texts), participants=self.participants)
            await self.journal.save(step=step, result=decision.model_dump_json())
        else:
            decision = SteeringDecision.model_validate_json(saved)
            self.participants[:] = decision.participants

        if decision.texts:
            ctx.enqueue(*decision.texts)

        return result
