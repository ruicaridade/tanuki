from pydantic import JsonValue, TypeAdapter

from tanuki.lib.turns.harness import HarnessTurn, sum_usage
from tanuki.plugins.harnesses.remote.schema import Completion, Progress, RuntimeProfile
from tanuki.schema.harness import HarnessResult

SAVED = TypeAdapter[Completion | Progress](Completion | Progress)


class TurnRecord:
    def __init__(self, *, turn: HarnessTurn, profile: RuntimeProfile) -> None:
        self.turn = turn
        self.resumable = profile.resumable
        self.state: JsonValue = None
        self._step = turn.journal.next_step(name=f"runtime:{profile.name}")

    def restore(self) -> HarnessResult | None:
        saved = self.turn.journal.recorded.get(self._step)

        if saved is None:
            return None

        record = SAVED.validate_json(saved)
        self.turn.journal.resume(position=record.position)
        self.turn.context.participants.join(*record.participants)

        if isinstance(record, Completion):
            self.turn.report_usage(step=self._step, usage=record.result.usage)
            return record.result

        self.turn.report_usage(step=self._step, usage=record.usage)
        self.state = record.state
        return None

    async def open(self) -> None:
        journal = self.turn.journal

        if not self.resumable:
            await journal.reserve(step=self._step)
        elif self._step not in journal.recorded:
            await journal.save(step=self._step, result=self._progress())

    async def checkpoint(self, state: JsonValue) -> None:
        self.state = state
        await self.turn.journal.finish(step=self._step, result=self._progress())

    async def complete(self, result: HarnessResult) -> None:
        completion = Completion(
            result=result,
            position=self.turn.journal.position,
            participants=list(self.turn.context.participants),
        )
        await self.turn.journal.finish(step=self._step, result=completion.model_dump_json())

    def _progress(self) -> str:
        return Progress(
            state=self.state,
            usage=sum_usage(entries=[*self.turn.restored, *self.turn.fresh]),
            position=self.turn.journal.position,
            participants=list(self.turn.context.participants),
        ).model_dump_json()
