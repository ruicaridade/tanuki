import asyncio
import secrets
from collections import deque
from dataclasses import dataclass, field
from hashlib import sha256
from typing import override
from uuid import UUID

from fastapi import APIRouter, Request, Response
from tanuki_protocol.isolation import IsolationPolicy, Placement
from tanuki_protocol.runtime import Assignment, Receipt, Registration, RuntimeEvent

from tanuki.errors.control import ControlStoppedError
from tanuki.errors.harness import HarnessRequestError
from tanuki.lib.harness import HarnessTurn
from tanuki.lib.mcp import respond
from tanuki.lib.models import ModelChoice
from tanuki.lib.plugin import HarnessPlugin
from tanuki.plugins.harnesses.remote.schema import Completion, RuntimePool
from tanuki.plugins.harnesses.remote.skills import bundle
from tanuki.routers.mcp import handshake
from tanuki.schema.harness import HarnessResult
from tanuki.schema.mcp import McpRequest, McpResponse

type Reply = McpResponse | Receipt | Response
type Message = McpRequest | RuntimeEvent


@dataclass
class Exchange:
    message: Message
    reply: asyncio.Future[Reply]


@dataclass
class Job:
    turn: HarnessTurn
    placement: Placement = field(default_factory=Placement)
    token: str = field(default_factory=lambda: secrets.token_urlsafe(32), repr=False)
    worker: UUID | None = None
    ready: asyncio.Event = field(default_factory=asyncio.Event)
    assignment: asyncio.Future[Assignment | None] = field(
        default_factory=lambda: asyncio.get_running_loop().create_future()
    )
    requests: asyncio.Queue[Exchange] = field(default_factory=lambda: asyncio.Queue(maxsize=32))
    receipts: dict[int, tuple[RuntimeEvent, Receipt]] = field(default_factory=dict)
    calls: dict[str | int, tuple[McpRequest, McpResponse]] = field(default_factory=dict)


def authorized(request: Request, token: str) -> bool:
    return "origin" not in request.headers and secrets.compare_digest(
        request.headers.get("authorization", "").encode(), f"Bearer {token}".encode()
    )


class RemoteHarness(HarnessPlugin):
    name = "remote"
    manages_workspace = True

    def __init__(
        self,
        *,
        pool: RuntimePool,
        additional: tuple[RuntimePool, ...] = (),
        minimum: IsolationPolicy | None = None,
    ) -> None:
        self.pools = (pool, *additional)
        self.minimum = minimum or IsolationPolicy()
        if len({item.token.get_secret_value() for item in self.pools}) != len(self.pools):
            raise ValueError("Each pool needs its own credential")
        self.jobs: dict[UUID, Job] = {}
        self.available = asyncio.Event()
        self.completed: deque[tuple[UUID, bytes, bytes, Receipt]] = deque(maxlen=256)

    @override
    def models(self) -> list[ModelChoice]:
        return [
            ModelChoice(
                model_id=model,
                name=f"{self.name} / {model}",
                summary=f"Hosted by {self.name}",
                best_for="Remote turns",
                alternatives=(),
            )
            for model in dict.fromkeys(name for item in self.pools for name in item.models)
        ]

    @override
    def routers(self) -> list[APIRouter]:
        router = APIRouter()
        router.add_api_route("/claim", self.claim, methods=["POST"], response_model=Assignment)
        router.add_api_route(
            "/{execution}/events", self.events_received, methods=["POST"], response_model=Receipt
        )
        router.add_api_route(
            "/{execution}/mcp",
            self.mcp,
            methods=["POST"],
            response_model=McpResponse,
            response_model_exclude_none=True,
        )
        return [router]

    async def claim(self, request: Request, registration: Registration) -> Assignment | Response:
        pool = next(
            (item for item in self.pools if authorized(request=request, token=item.token.get_secret_value())),
            None,
        )
        if pool is None:
            return Response(status_code=401)
        if (
            registration.harness != self.name
            or not registration.models.issubset(pool.models)
            or registration.placement != pool.placement
        ):
            return Response(status_code=403)
        try:
            async with asyncio.timeout(15):
                while True:
                    for job in self.jobs.values():
                        if (
                            job.worker is None
                            and job.turn.model.choice.model_id in registration.models
                            and self.eligible(turn=job.turn, pool=pool)
                        ):
                            job.placement = pool.placement
                            job.worker = registration.worker
                            job.ready.set()
                            return await asyncio.shield(job.assignment) or Response(status_code=409)
                    self.available.clear()
                    await self.available.wait()
        except TimeoutError:
            return Response(status_code=204)

    async def events_received(self, request: Request, execution: UUID, event: RuntimeEvent) -> Reply:
        if event.kind == "completed":
            for identifier, credential, digest, receipt in self.completed:
                if (
                    identifier == execution
                    and secrets.compare_digest(
                        credential, sha256(request.headers.get("authorization", "").encode()).digest()
                    )
                    and digest == sha256(event.model_dump_json().encode()).digest()
                ):
                    return receipt
        return await self.forward(request=request, execution=execution, message=event)

    async def mcp(self, request: Request, execution: UUID, message: McpRequest) -> Reply:
        return await self.forward(request=request, execution=execution, message=message)

    async def forward(self, request: Request, execution: UUID, message: Message) -> Reply:
        job = self.jobs.get(execution)
        if job is None or not authorized(request=request, token=job.token):
            return Response(status_code=401)
        future = asyncio.Future[Reply]()
        try:
            job.requests.put_nowait(Exchange(message=message, reply=future))
        except asyncio.QueueFull:
            return Response(status_code=429)
        return await asyncio.shield(future)

    def eligible(self, turn: HarnessTurn, pool: RuntimePool) -> bool:
        return (
            turn.model.choice.model_id in pool.models
            and pool.placement.satisfies(policy=self.minimum)
            and pool.placement.satisfies(policy=turn.context.bot.config.isolation)
        )

    def limit(self, turn: HarnessTurn) -> float:
        return min(
            turn.timeout,
            self.minimum.timeout_seconds or turn.timeout,
            turn.context.bot.config.isolation.timeout_seconds or turn.timeout,
        )

    @override
    async def run(self, turn: HarnessTurn) -> HarnessResult:
        journal = turn.journal
        step = journal.next_step(name=f"remote:{self.name}")
        if (saved := journal.recorded.get(step)) is not None:
            completed = Completion.model_validate_json(saved)
            turn.context.participants[:] = completed.participants
            journal.position = completed.position
            return completed.result

        if not any(self.eligible(turn=turn, pool=pool) for pool in self.pools):
            raise HarnessRequestError("No compatible worker pool")
        identifier = journal.request_id
        job = Job(turn=turn)
        self.jobs[identifier] = job
        self.available.set()
        try:
            async with asyncio.timeout(self.limit(turn=turn)):
                await job.ready.wait()
                await self.dispatch(job=job, step=step)
                return await self.serve(job=job, step=step)
        finally:
            del self.jobs[identifier]
            if not job.assignment.done():
                job.assignment.set_result(None)
            while not job.requests.empty():
                job.requests.get_nowait().reply.set_result(Response(status_code=410))

    async def dispatch(self, job: Job, step: str) -> None:
        turn = job.turn
        journal = turn.journal
        if journal.control:
            policy = await journal.control.check()
            if policy and any(
                value is not None
                for value in (
                    policy.hourly_requests,
                    policy.daily_requests,
                    policy.hourly_usd,
                    policy.daily_usd,
                )
            ):
                raise ControlStoppedError("The worker cannot enforce this model budget")
        assignment = Assignment(
            skills=await bundle(turn=turn),
            execution=journal.request_id,
            lease=job.token,
            model=turn.model.choice.model_id,
            session=turn.context.session_id,
            instructions=turn.instructions,
            text=turn.text,
            state=turn.state,
            thinking=turn.context.bot.config.thinking,
            builtin_tools=frozenset() if turn.isolated else frozenset(turn.context.bot.config.builtin_tools),
            isolated=turn.isolated,
            output_schema=turn.output_type.model_json_schema() if turn.output_type else None,
            timeout=self.limit(turn=turn),
            placement=job.placement,
            request_limit=turn.request_limit,
        )
        await journal.reserve(step=step)
        job.assignment.set_result(assignment)

    async def serve(self, job: Job, step: str) -> HarnessResult:
        journal = job.turn.journal
        while True:
            exchange = await job.requests.get()
            try:
                if journal.control:
                    await journal.control.check()
                message = exchange.message
                if isinstance(message, McpRequest):
                    exchange.reply.set_result(await self.tool(job=job, message=message))
                    continue
                if message.sequence in job.receipts:
                    previous, receipt = job.receipts[message.sequence]
                    exchange.reply.set_result(receipt if message == previous else Response(status_code=409))
                    continue
                if message.sequence != len(job.receipts) + 1:
                    exchange.reply.set_result(Response(status_code=409))
                    continue
                if message.kind in {"failed", "cancelled"}:
                    exchange.reply.set_result(Receipt(sequence=message.sequence))
                    raise HarnessRequestError(f"Remote execution {message.kind}")
                steer = job.turn.steer
                receipt = Receipt(
                    sequence=message.sequence,
                    steering=list(await steer()) if message.kind == "steer" and steer else [],
                )
                job.receipts[message.sequence] = (message, receipt)
                if message.kind == "completed" and message.result:
                    result = message.result
                    if job.turn.output_type:
                        job.turn.output_type.model_validate_json(result.output)
                    completion = Completion(
                        result=result, position=journal.position, participants=job.turn.context.participants
                    )
                    await journal.finish(step=step, result=completion.model_dump_json())
                    self.completed.append(
                        (
                            journal.request_id,
                            sha256(f"Bearer {job.token}".encode()).digest(),
                            sha256(message.model_dump_json().encode()).digest(),
                            receipt,
                        )
                    )
                    exchange.reply.set_result(receipt)
                    return result
                exchange.reply.set_result(receipt)
            finally:
                if not exchange.reply.done():
                    exchange.reply.set_result(Response(status_code=410))

    async def tool(self, job: Job, message: McpRequest) -> McpResponse | Response:
        ready = handshake(message=message)
        if ready is not None:
            return ready
        if message.id is None:
            return Response(status_code=400)
        if message.id in job.calls:
            previous, reply = job.calls[message.id]
            return reply if previous == message else Response(status_code=409)
        journal = job.turn.journal
        policy = await journal.control.check() if journal.control else None
        tools = {
            tool.spec.name: tool
            for tool in job.turn.tools
            if not policy or tool.spec.name not in policy.approval_tools
        }
        response = await respond(request=message, tools=tools, journal=journal)
        if message.method == "tools/call":
            job.calls[message.id] = (message, response)
        return response


class ClaudeHarness(RemoteHarness):
    name = "claude"

    @override
    def eligible(self, turn: HarnessTurn, pool: RuntimePool) -> bool:
        return pool.placement.workspace == "local" and super().eligible(turn=turn, pool=pool)


class CodexHarness(ClaudeHarness):
    name = "codex"
