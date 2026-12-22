from contextlib import AbstractContextManager, nullcontext
from uuid import UUID

from tanuki.errors.control import ControlStoppedError
from tanuki.errors.harness import HarnessRequestError, WorkerInterruptedError
from tanuki.lib.clock import utc_now
from tanuki.lib.turns.harness import HarnessTurn
from tanuki.plugins.harnesses.remote.calls import ToolCalls
from tanuki.plugins.harnesses.remote.errors import MessageConflictError
from tanuki.plugins.harnesses.remote.exchange import Call, Report
from tanuki.plugins.harnesses.remote.lease import Lease, Worker
from tanuki.plugins.harnesses.remote.receipts import FinalReceipts, Receipts
from tanuki.plugins.harnesses.remote.record import TurnRecord
from tanuki.plugins.harnesses.remote.schema import RuntimeProfile
from tanuki.plugins.harnesses.remote.skills import bundle
from tanuki.schema.events.bot import BotTurnResumed
from tanuki.schema.harness import HarnessResult
from tanuki.schema.turn import TurnUsage
from tanuki_protocol.runtime import Assignment, Receipt, RuntimeEvent


class RemoteTurn:
    def __init__(
        self,
        *,
        turn: HarnessTurn,
        profile: RuntimeProfile,
        lease: Lease,
        worker: Worker,
        record: TurnRecord,
        calls: ToolCalls,
        finals: FinalReceipts,
    ) -> None:
        self.turn = turn
        self.profile = profile
        self.lease = lease
        self.worker = worker
        self.record = record
        self.calls = calls
        self.finals = finals
        self.receipts = Receipts()
        self.charge_id: UUID | None = None

    async def run(self) -> HarnessResult:
        await self._check_budget()
        assignment = await self._assignment()
        await self.record.open()

        if self.record.state is not None:
            context = self.turn.context
            await context.events.emit(event=BotTurnResumed(bot_id=context.bot.id))

        self.lease.assign(assignment=assignment)

        with self._workspace():
            return await self._converse()

    async def _check_budget(self) -> None:
        policy = await self.turn.control.check()

        if policy is None:
            return

        if policy.limited and self.profile.harness != "pydantic-ai":
            raise ControlStoppedError("The worker cannot enforce this model budget")

    async def _assignment(self) -> Assignment:
        turn = self.turn
        config = turn.context.bot.config

        return Assignment(
            runtime=self.profile.name,
            skills=await bundle(turn=turn),
            execution=turn.journal.request_id,
            lease=self.lease.token,
            model=turn.model.choice.model_id,
            session=turn.context.session_id,
            instructions=turn.instructions,
            text=turn.text,
            state=turn.state,
            resume=self.record.state,
            thinking=config.thinking,
            builtin_tools=frozenset() if turn.isolated else frozenset(config.builtin_tools),
            isolated=turn.isolated,
            workspace=turn.context.workspace is not None,
            output_schema=turn.output_type.model_json_schema() if turn.output_type else None,
            timeout=self.lease.requirements.time_limit,
            placement=self.worker.registration.placement,
            request_limit=turn.request_limit,
        )

    def _workspace(self) -> AbstractContextManager[None]:
        workspace = self.turn.context.workspace
        return nullcontext() if workspace is None else workspace.attach(files=self.lease.files)

    async def _converse(self) -> HarnessResult:
        while True:
            exchange = await self.lease.receive()
            self.worker.seen = utc_now()

            with exchange.answering():
                await self.turn.control.check()
                await self.turn.journal.commit()

                match exchange:
                    case Call(message=request):
                        exchange.answer(await self.calls.answer(request=request))
                    case Report(message=event):
                        exchange.answer(await self._acknowledge(event=event))

                        if (result := self._outcome(event=event)) is not None:
                            return result

    async def _acknowledge(self, event: RuntimeEvent) -> Receipt:
        if (previous := self.receipts.find(event=event)) is not None:
            return previous

        receipt = await self._handle(event=event)
        self.receipts.add(event=event, receipt=receipt)

        if event.kind == "completed":
            self.finals.add(
                execution=self.turn.journal.request_id, token=self.lease.token, event=event, receipt=receipt
            )

        return receipt

    async def _handle(self, event: RuntimeEvent) -> Receipt:
        match event:
            case RuntimeEvent(kind="ready"):
                return Receipt(sequence=event.sequence, instructions=await self._prepare())
            case RuntimeEvent(kind="steer") if self.turn.steer is not None:
                return Receipt(sequence=event.sequence, steering=list(await self.turn.steer()))
            case RuntimeEvent(kind="request"):
                await self._charge()
            case RuntimeEvent(kind="checkpoint"):
                if not self.record.resumable:
                    raise MessageConflictError()

                await self.record.checkpoint(state=event.checkpoint)
            case RuntimeEvent(usage=usage) if usage is not None:
                self.turn.report_usage(usage=usage)
                await self._settle(usage=usage)
            case RuntimeEvent(result=result) if result is not None:
                await self.record.complete(result=result)

        return Receipt(sequence=event.sequence)

    def _outcome(self, event: RuntimeEvent) -> HarnessResult | None:
        if event.kind == "interrupted" and self.record.resumable:
            raise WorkerInterruptedError("Remote execution interrupted")

        if event.kind in {"failed", "interrupted"}:
            raise HarnessRequestError(f"Remote execution {event.kind}")

        return self.record.result

    async def _charge(self) -> None:
        self.charge_id = await self.turn.control.reserve()
        await self.turn.journal.commit()

    async def _settle(self, usage: TurnUsage) -> None:
        if self.charge_id is None:
            return

        charge_id, self.charge_id = self.charge_id, None
        await self.turn.control.settle(charge_id=charge_id, cost=usage.cost_usd)
        await self.turn.journal.commit()

    async def _prepare(self) -> str | None:
        files = self.lease.files
        files.replace = self.record.state is None

        try:
            notes = [await prepare(files) for prepare in self.turn.prepare]
        finally:
            files.replace = True

        return "\n\n".join(note for note in notes if note is not None) or None
