import asyncio
from typing import ClassVar, override

from fastapi import APIRouter
from pydantic import SecretStr, ValidationError

from tanuki.errors.harness import HarnessRequestError
from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.engine.hooks import HookContext, hook
from tanuki.lib.turns.harness import HarnessTurn
from tanuki.plugin.runtime import ModelChoice, RuntimePlugin
from tanuki.plugins.harnesses.remote.calls import ToolCalls
from tanuki.plugins.harnesses.remote.dispatcher import Dispatcher
from tanuki.plugins.harnesses.remote.lease import Requirements
from tanuki.plugins.harnesses.remote.receipts import FinalReceipts
from tanuki.plugins.harnesses.remote.record import TurnRecord
from tanuki.plugins.harnesses.remote.router import create_router
from tanuki.plugins.harnesses.remote.schema import RuntimePool, RuntimeProfile
from tanuki.plugins.harnesses.remote.turn import RemoteTurn
from tanuki.schema.events.control import ApprovalDecided
from tanuki.schema.harness import HarnessResult
from tanuki_protocol.isolation import IsolationPolicy, Placement
from tanuki_protocol.runtime import DEFAULT_RUNTIME_NAMES, HarnessKind, RuntimeName


class RemoteHarness(RuntimePlugin):
    worker_harness: ClassVar[HarnessKind] = "pydantic-ai"
    resumable: ClassVar[bool] = True

    def __init__(
        self,
        *,
        pool: RuntimePool,
        name: RuntimeName | None = None,
        additional: tuple[RuntimePool, ...] = (),
        minimum: IsolationPolicy | None = None,
    ) -> None:
        try:
            self.profile = RuntimeProfile(
                name=name if name is not None else DEFAULT_RUNTIME_NAMES[self.worker_harness],
                harness=self.worker_harness,
                resumable=self.resumable,
            )
        except ValidationError as error:
            raise PluginRegistrationError(f"Invalid runtime name {name!r}") from error

        self.pools = (pool, *additional)
        self.minimum = minimum or IsolationPolicy()
        self.dispatcher = Dispatcher(profile=self.profile, pools=self.pools)
        self.finals = FinalReceipts()

    @property
    @override
    def name(self) -> str:
        return self.profile.name

    @property
    @override
    def worker_tokens(self) -> tuple[SecretStr, ...]:
        return tuple(pool.token for pool in self.pools)

    @override
    def models(self) -> list[ModelChoice]:
        return [
            ModelChoice(
                model_id=model,
                name=model,
                summary=f"Hosted by {self.name}",
                best_for="Remote turns",
                alternatives=(),
            )
            for model in dict.fromkeys(name for pool in self.pools for name in pool.models)
        ]

    @override
    def routers(self) -> list[APIRouter]:
        return [create_router(dispatcher=self.dispatcher, pools=self.pools, finals=self.finals)]

    @hook(ApprovalDecided, name="resume_worker")
    async def resume_worker(self, event: ApprovalDecided, context: HookContext) -> None:
        self.dispatcher.settle_approval(approval_id=event.approval_id)

    @override
    async def drain(self) -> None:
        await self.dispatcher.drain()

    @override
    async def dispatch(self, turn: HarnessTurn) -> HarnessResult:
        record = TurnRecord(turn=turn, profile=self.profile)

        if (result := record.restore()) is not None:
            return result

        requirements = Requirements(
            model=turn.model.choice.model_id,
            policies=(self.minimum, turn.context.bot.config.isolation),
            timeout=turn.timeout,
        )

        with self.dispatcher.offer(execution=turn.journal.request_id, requirements=requirements) as lease:
            deadline = asyncio.timeout(requirements.time_limit)

            try:
                async with deadline:
                    worker = await lease.claimed()
                    return await RemoteTurn(
                        turn=turn,
                        profile=self.profile,
                        lease=lease,
                        worker=worker,
                        record=record,
                        calls=ToolCalls(turn=turn, lease=lease, record=record),
                        finals=self.finals,
                    ).run()
            except TimeoutError as error:
                if lease.worker is None or not deadline.expired():
                    raise

                raise HarnessRequestError("The turn exceeded its time limit") from error


class NativeHarness(RemoteHarness):
    resumable = False

    def __init__(
        self,
        *,
        pool: RuntimePool,
        name: RuntimeName | None = None,
        additional: tuple[RuntimePool, ...] = (),
        minimum: IsolationPolicy | None = None,
    ) -> None:
        super().__init__(name=name, pool=pool, additional=additional, minimum=minimum)
        local = Placement()
        if any(candidate.placement != local for candidate in self.pools):
            raise PluginRegistrationError(f"{self.name} requires a local environment and workspace")
        if not local.satisfies(policy=self.minimum):
            raise PluginRegistrationError(f"{self.name} cannot meet the requested isolation policy")


class ClaudeHarness(NativeHarness):
    worker_harness = "claude"


class CodexHarness(NativeHarness):
    worker_harness = "codex"
