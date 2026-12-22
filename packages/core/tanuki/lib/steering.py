from collections.abc import Awaitable, Callable, Sequence
from uuid import UUID

from tanuki.lib.checkpoints import TurnJournal
from tanuki.schema.checkpoint import SteeringDecision

type Steer = Callable[[], Awaitable[Sequence[str]]]


def checkpoint_steering(steer: Steer, journal: TurnJournal, participants: list[UUID | None]) -> Steer:
    async def poll() -> list[str]:
        replayed: list[str] = []

        while (saved := journal.replay(name="steering")) is not None:
            decision = SteeringDecision.model_validate_json(journal.recorded[saved])
            participants[:] = decision.participants
            replayed.extend(decision.texts)

        if replayed:
            return replayed

        step = journal.next_step(name="steering")
        decision = SteeringDecision(texts=list(await steer()), participants=participants)
        await journal.save(step=step, result=decision.model_dump_json())
        return decision.texts

    return poll
