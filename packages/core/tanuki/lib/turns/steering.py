from collections.abc import Awaitable, Callable, Sequence

from tanuki.lib.engine.checkpoints import Journal
from tanuki.lib.turns.participants import Participants
from tanuki.schema.checkpoint import SteeringDecision

type Steer = Callable[[], Awaitable[Sequence[str]]]


def checkpoint_steering(steer: Steer, journal: Journal, participants: Participants) -> Steer:
    async def poll() -> list[str]:
        replayed: list[str] = []

        while (saved := journal.replay(name="steering")) is not None:
            decision = SteeringDecision.model_validate_json(journal.recorded[saved])
            participants.join(*decision.participants)
            replayed.extend(decision.texts)

        if replayed:
            return replayed

        step = journal.next_step(name="steering")
        decision = SteeringDecision(texts=list(await steer()), participants=list(participants))
        await journal.save(step=step, result=decision.model_dump_json())
        return decision.texts

    return poll
