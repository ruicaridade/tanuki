from collections.abc import Awaitable, Callable
from uuid import uuid4

from tanuki.errors.control import ControlStoppedError
from tanuki.lib.engine.checkpoints import OPERATION, Journal
from tanuki.lib.policy.control import TurnControl


class ToolExecutor:
    def __init__(self, journal: Journal, control: TurnControl | None) -> None:
        self.journal = journal
        self.control = control

    async def execute[Result](
        self,
        *,
        name: str,
        call_id: str,
        arguments: str,
        external_write: bool,
        require_approval: bool,
        invoke: Callable[[], Awaitable[Result]],
        encode: Callable[[Result], str],
        decode: Callable[[str], Result],
        failure: Callable[[Exception], str | None],
    ) -> Result:
        journal = self.journal
        if OPERATION.get() is not None:
            if self.control is not None:
                policy = await self.control.check()
                if require_approval or (
                    policy and (name in policy.approval_tools or name in policy.denied_tools)
                ):
                    raise ControlStoppedError("A nested tool cannot run with this policy")
            with OPERATION.set(uuid4()):
                return await invoke()

        step = journal.next_step(name=f"tool:{name}:{call_id}")
        saved = journal.recorded.get(step)
        if saved is not None:
            return decode(saved)

        if self.control is not None:
            await self.control.authorize(
                step=step, tool=name, arguments=arguments, require_approval=require_approval
            )

        operation_id = await journal.reserve(step=step) if external_write else None
        with OPERATION.set(operation_id):
            try:
                async with journal.db.begin_nested():
                    result = await invoke()
            except Exception as error:
                outcome = failure(error)
                if outcome is not None:
                    await self._record(step=step, outcome=outcome, external_write=external_write)
                raise

            await self._record(step=step, outcome=encode(result), external_write=external_write)
            return result

    async def _record(self, step: str, outcome: str, external_write: bool) -> None:
        if external_write:
            await self.journal.finish(step=step, result=outcome)
        else:
            await self.journal.save(step=step, result=outcome)
