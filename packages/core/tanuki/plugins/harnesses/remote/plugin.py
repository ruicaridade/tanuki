import asyncio
import secrets
from collections import deque
from contextlib import AbstractContextManager, nullcontext
from dataclasses import dataclass, field
from datetime import datetime, timedelta
from decimal import Decimal
from hashlib import sha256
from typing import ClassVar, override
from uuid import UUID

from fastapi import APIRouter, Request, Response
from pydantic import JsonValue, SecretStr, TypeAdapter, ValidationError

from tanuki.errors.control import ApprovalPendingError, ControlStoppedError
from tanuki.errors.harness import HarnessRequestError, WorkerInterruptedError
from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.clock import utc_now
from tanuki.lib.dependencies import AdminUser
from tanuki.lib.harness import HarnessTurn, sum_usage
from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.mcp import respond
from tanuki.lib.models import ModelChoice
from tanuki.lib.plugin import RuntimePlugin
from tanuki.lib.state import Database, EventSinkDep
from tanuki.plugins.harnesses.remote.files import FILE_LIMIT, WorkerFiles
from tanuki.plugins.harnesses.remote.schema import (
    Completion,
    Progress,
    RuntimePool,
    WorkerDetail,
    WorkerUpdate,
)
from tanuki.plugins.harnesses.remote.skills import bundle
from tanuki.routers.mcp import handshake
from tanuki.schema.events.control import ApprovalDecided, WorkerUpdated
from tanuki.schema.harness import HarnessResult
from tanuki.schema.mcp import McpCall, McpError, McpRequest, McpResponse
from tanuki_protocol.isolation import IsolationPolicy, Placement
from tanuki_protocol.runtime import (
    DEFAULT_RUNTIME_NAMES,
    Assignment,
    FileOutcome,
    FileRequest,
    HarnessKind,
    Receipt,
    Registration,
    RuntimeEvent,
    RuntimeName,
)

type Reply = McpResponse | Receipt | Response
type Message = McpRequest | RuntimeEvent
RECORD = TypeAdapter[Completion | Progress](Completion | Progress)
SILENCE_LIMIT = 45
EVENT_LIMIT = 32 * 1024 * 1024


@dataclass
class Exchange:
    message: Message
    reply: asyncio.Future[Reply]


@dataclass
class Job:
    turn: HarnessTurn
    state: JsonValue = None
    placement: Placement = field(default_factory=Placement)
    token: str = field(default_factory=lambda: secrets.token_urlsafe(32), repr=False)
    worker: UUID | None = None
    approval: asyncio.Event | None = None
    ready: asyncio.Event = field(default_factory=asyncio.Event)
    assignment: asyncio.Future[Assignment | None] = field(
        default_factory=lambda: asyncio.get_running_loop().create_future()
    )
    requests: asyncio.Queue[Exchange | None] = field(default_factory=lambda: asyncio.Queue(maxsize=32))
    receipts: dict[int, tuple[bytes, Receipt]] = field(default_factory=dict)
    calls: dict[str | int, tuple[McpRequest, McpResponse]] = field(default_factory=dict)
    files: WorkerFiles = field(default_factory=WorkerFiles)


def authorized(request: Request, token: str) -> bool:
    return "origin" not in request.headers and secrets.compare_digest(
        request.headers.get("authorization", "").encode(), f"Bearer {token}".encode()
    )


@dataclass
class Worker:
    registration: Registration
    seen: datetime = field(default_factory=utc_now)
    control: WorkerUpdate = field(default_factory=lambda: WorkerUpdate(state="ready"))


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
            self._name = TypeAdapter(RuntimeName).validate_python(
                name if name is not None else DEFAULT_RUNTIME_NAMES[self.worker_harness]
            )
        except ValidationError as error:
            raise PluginRegistrationError(f"Invalid runtime name {name!r}") from error

        self.pools = (pool, *additional)
        self.minimum = minimum or IsolationPolicy()
        self.jobs: dict[UUID, Job] = {}
        self.approvals: dict[UUID, asyncio.Event] = {}
        self.workers: dict[UUID, Worker] = {}
        self.available = asyncio.Event()
        self.draining = False
        self.settled = asyncio.Event()
        self.completed: deque[tuple[UUID, bytes, bytes, Receipt]] = deque(maxlen=256)

    @property
    @override
    def name(self) -> str:
        return self._name

    @property
    @override
    def worker_tokens(self) -> tuple[SecretStr, ...]:
        return tuple(pool.token for pool in self.pools)

    @hook(ApprovalDecided, name="resume_worker")
    async def resume_worker(self, event: ApprovalDecided, context: HookContext) -> None:
        signal = self.approvals.get(event.approval_id)
        if signal is not None:
            signal.set()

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
            for model in dict.fromkeys(name for item in self.pools for name in item.models)
        ]

    @override
    def routers(self) -> list[APIRouter]:
        router = APIRouter()
        router.add_api_route("/claim", self.claim, methods=["POST"], response_model=Assignment)
        router.add_api_route(
            "/{execution}/events",
            self.events_received,
            methods=["POST"],
            response_model=Receipt,
            max_body_size=EVENT_LIMIT,
        )
        router.add_api_route(
            "/{execution}/mcp",
            self.mcp,
            methods=["POST"],
            response_model=McpResponse,
            response_model_exclude_none=True,
        )
        router.add_api_route(
            "/{execution}/files", self.next_file, methods=["POST"], response_model=FileRequest
        )
        router.add_api_route("/{execution}/files/{identifier}", self.send_file, methods=["GET"])
        router.add_api_route(
            "/{execution}/files/{identifier}",
            self.receive_file,
            methods=["PUT"],
            max_body_size=FILE_LIMIT,
        )
        router.add_api_route("/workers", self.workers_list, methods=["GET"])
        router.add_api_route(
            "/workers/{identifier}", self.update_worker, methods=["PATCH"], response_model=None
        )
        return [router]

    async def workers_list(self, user: AdminUser, db: Database) -> list[WorkerDetail]:
        active = {job.worker: identifier for identifier, job in self.jobs.items()}
        now = utc_now()
        details = [
            WorkerDetail(
                worker=identifier,
                models=worker.registration.models,
                placement=worker.registration.placement,
                seen=worker.seen,
                online=now - worker.seen < timedelta(seconds=45),
                execution=active.get(identifier),
                state=worker.control.state,
            )
            for identifier, worker in self.workers.items()
        ]
        await db.commit()
        return details

    async def update_worker(
        self, identifier: UUID, body: WorkerUpdate, user: AdminUser, db: Database, events: EventSinkDep
    ) -> Response:
        worker = self.workers.get(identifier)
        if worker is None:
            return Response(status_code=404)
        if worker.control.state == "revoked":
            return Response(status_code=409)
        await events.emit(
            event=WorkerUpdated(
                worker=identifier,
                runtime=self.name,
                harness=self.worker_harness,
                user_id=user.id,
                state=body.state,
            )
        )
        await db.commit()
        worker.control = body
        self.available.set()
        if body.state == "revoked":
            for job in self.jobs.values():
                if job.worker == identifier:
                    job.token = secrets.token_urlsafe(32)
                    job.files.close()
                    if job.approval is not None:
                        job.approval.set()
                    if not job.requests.full():
                        job.requests.put_nowait(None)
        return Response(status_code=204)

    async def claim(self, request: Request, registration: Registration) -> Assignment | Response:
        pool = next(
            (item for item in self.pools if authorized(request=request, token=item.token.get_secret_value())),
            None,
        )
        if pool is None:
            return Response(status_code=401)
        if (
            registration.runtime != self.name
            or registration.harness != self.worker_harness
            or not registration.models.issubset(pool.models)
            or registration.placement != pool.placement
        ):
            return Response(status_code=403)
        if registration.worker not in self.workers:
            cutoff = utc_now() - timedelta(hours=1)
            active = {job.worker for job in self.jobs.values()}
            self.workers = {
                identifier: worker
                for identifier, worker in self.workers.items()
                if worker.seen >= cutoff or worker.control.state != "ready" or identifier in active
            }
        worker = self.workers.setdefault(registration.worker, Worker(registration=registration))
        if worker.registration != registration or any(
            job.worker == registration.worker for job in self.jobs.values()
        ):
            return Response(status_code=409)
        worker.seen = utc_now()
        try:
            async with asyncio.timeout(15):
                while True:
                    if worker.control.state == "revoked":
                        return Response(status_code=403)
                    if self.draining or worker.control.state == "draining":
                        self.available.clear()
                        await self.available.wait()
                        continue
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

    async def next_file(
        self, request: Request, execution: UUID, outcome: FileOutcome | None = None
    ) -> FileRequest | Response:
        job = self.leased(request=request, execution=execution)
        if job is None:
            return Response(status_code=401)
        return await job.files.next_request(outcome=outcome) or Response(status_code=204)

    async def send_file(self, request: Request, execution: UUID, identifier: UUID) -> Response:
        job = self.leased(request=request, execution=execution)
        if job is None:
            return Response(status_code=401)
        transfer = job.files.find(identifier=identifier)
        if transfer is None or transfer.request.operation != "write":
            return Response(status_code=404)
        return Response(content=transfer.content, media_type="application/octet-stream")

    async def receive_file(self, request: Request, execution: UUID, identifier: UUID) -> Response:
        job = self.leased(request=request, execution=execution)
        if job is None:
            return Response(status_code=401)
        transfer = job.files.find(identifier=identifier)
        if transfer is None or transfer.request.operation != "read":
            return Response(status_code=404)
        content = await request.body()
        if not transfer.answer.done():
            transfer.answer.set_result(content)
        return Response(status_code=204)

    def leased(self, request: Request, execution: UUID) -> Job | None:
        job = self.jobs.get(execution)
        return job if job is not None and authorized(request=request, token=job.token) else None

    async def forward(self, request: Request, execution: UUID, message: Message) -> Reply:
        job = self.leased(request=request, execution=execution)
        if job is None:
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
    async def drain(self) -> None:
        self.draining = True

        while any(
            job.worker is not None and (job.approval is None or not self.resumable)
            for job in self.jobs.values()
        ):
            self.settled.clear()
            await self.settled.wait()

    @override
    async def dispatch(self, turn: HarnessTurn) -> HarnessResult:
        journal = turn.journal
        step = journal.next_step(name=f"runtime:{self.name}")
        state: JsonValue = None

        if (saved := journal.recorded.get(step)) is not None:
            record = RECORD.validate_json(saved)
            turn.context.participants[:] = record.participants
            if isinstance(record, Completion):
                journal.position = record.position
                turn.report_usage(step=step, usage=record.result.usage)
                return record.result

            journal.resume(position=record.position)
            turn.report_usage(step=step, usage=record.usage)
            state = record.state

        if not any(self.eligible(turn=turn, pool=pool) for pool in self.pools):
            raise HarnessRequestError("No compatible worker pool")
        identifier = journal.request_id
        job = Job(turn=turn, state=state)
        self.jobs[identifier] = job
        self.available.set()
        deadline = asyncio.timeout(self.limit(turn=turn))
        try:
            async with deadline:
                await job.ready.wait()
                await self.assign(job=job, step=step)
                with self.workspace(job=job):
                    return await self.serve(job=job, step=step)
        except TimeoutError as error:
            if job.worker is None or not deadline.expired():
                raise
            raise HarnessRequestError("The turn exceeded its time limit") from error
        finally:
            del self.jobs[identifier]
            job.files.close()
            self.settled.set()
            if not job.assignment.done():
                job.assignment.set_result(None)
            while not job.requests.empty():
                pending = job.requests.get_nowait()
                if pending is not None:
                    pending.reply.set_result(Response(status_code=410))

    def workspace(self, job: Job) -> AbstractContextManager[None]:
        workspace = job.turn.context.workspace
        return nullcontext() if workspace is None else workspace.attach(files=job.files)

    async def assign(self, job: Job, step: str) -> None:
        turn = job.turn
        journal = turn.journal
        policy = await turn.control.check()
        if policy and any(
            value is not None
            for value in (
                policy.hourly_requests if self.worker_harness != "pydantic-ai" else None,
                policy.daily_requests if self.worker_harness != "pydantic-ai" else None,
                policy.hourly_usd,
                policy.daily_usd,
            )
        ):
            raise ControlStoppedError("The worker cannot enforce this model budget")
        assignment = Assignment(
            runtime=self.name,
            skills=await bundle(turn=turn),
            execution=journal.request_id,
            lease=job.token,
            model=turn.model.choice.model_id,
            session=turn.context.session_id,
            instructions=turn.instructions,
            text=turn.text,
            state=turn.state,
            resume=job.state,
            thinking=turn.context.bot.config.thinking,
            builtin_tools=frozenset() if turn.isolated else frozenset(turn.context.bot.config.builtin_tools),
            isolated=turn.isolated,
            workspace=turn.context.workspace is not None,
            output_schema=turn.output_type.model_json_schema() if turn.output_type else None,
            timeout=self.limit(turn=turn),
            placement=job.placement,
            request_limit=turn.request_limit,
        )
        if not self.resumable:
            await journal.reserve(step=step)
        elif step not in journal.recorded:
            await journal.save(step=step, result=self.progress(job=job).model_dump_json())
        if job.worker is None or self.workers[job.worker].control.state == "revoked":
            raise HarnessRequestError("Assignment revoked")
        job.assignment.set_result(assignment)

    def progress(self, job: Job) -> Progress:
        turn = job.turn
        return Progress(
            state=job.state,
            usage=sum_usage(entries=[*turn.restored, *turn.fresh]),
            position=turn.journal.position,
            participants=turn.context.participants,
        )

    async def serve(self, job: Job, step: str) -> HarnessResult:
        journal = job.turn.journal
        while True:
            try:
                async with asyncio.timeout(SILENCE_LIMIT):
                    exchange = await job.requests.get()
            except TimeoutError as error:
                raise WorkerInterruptedError("Worker stopped responding") from error
            if exchange is None or job.worker is None:
                raise HarnessRequestError("Worker disconnected")
            worker = self.workers[job.worker]
            worker.seen = utc_now()
            try:
                if worker.control.state == "revoked":
                    raise HarnessRequestError("Worker revoked")
                await job.turn.control.check()
                await journal.commit()
                message = exchange.message
                if isinstance(message, McpRequest):
                    exchange.reply.set_result(await self.tool(job=job, message=message))
                    continue
                reply = await self.receive(job=job, step=step, message=message)
                exchange.reply.set_result(reply)
                if isinstance(reply, Response):
                    continue
                if message.kind == "interrupted" and self.resumable:
                    raise WorkerInterruptedError("Remote execution interrupted")
                if message.kind in {"failed", "interrupted"}:
                    raise HarnessRequestError(f"Remote execution {message.kind}")
                if message.result is not None:
                    return message.result
            finally:
                if not exchange.reply.done():
                    exchange.reply.set_result(Response(status_code=410))

    async def receive(self, job: Job, step: str, message: RuntimeEvent) -> Receipt | Response:
        journal = job.turn.journal
        digest = sha256(message.model_dump_json().encode()).digest()
        if message.sequence in job.receipts:
            previous, receipt = job.receipts[message.sequence]
            return receipt if digest == previous else Response(status_code=409)
        if message.sequence != len(job.receipts) + 1 or (message.kind == "checkpoint" and not self.resumable):
            return Response(status_code=409)

        receipt = await self.acknowledge(job=job, message=message)
        job.receipts[message.sequence] = (digest, receipt)

        if message.kind == "checkpoint":
            job.state = message.checkpoint
            await journal.finish(step=step, result=self.progress(job=job).model_dump_json())

        if message.result is not None:
            completion = Completion(
                result=message.result, position=journal.position, participants=job.turn.context.participants
            )
            await journal.finish(step=step, result=completion.model_dump_json())
            credential = sha256(f"Bearer {job.token}".encode()).digest()
            self.completed.append((journal.request_id, credential, digest, receipt))
        return receipt

    async def acknowledge(self, job: Job, message: RuntimeEvent) -> Receipt:
        journal = job.turn.journal
        if message.usage is not None:
            job.turn.report_usage(usage=message.usage)
        if message.kind == "request":
            policy = await job.turn.control.check(lock=True)
            if policy and (policy.hourly_usd is not None or policy.daily_usd is not None):
                raise ControlStoppedError("The worker cannot enforce a dollar limit")
            await job.turn.control.reserve(estimate=Decimal(0))
            await journal.commit()
        steer = job.turn.steer
        return Receipt(
            sequence=message.sequence,
            instructions=await self.prepare(job=job) if message.kind == "ready" else None,
            steering=list(await steer()) if message.kind == "steer" and steer else [],
        )

    async def prepare(self, job: Job) -> str | None:
        job.files.replace = job.state is None
        try:
            notes = [await prepare(job.files) for prepare in job.turn.prepare]
        finally:
            job.files.replace = True
        return "\n\n".join(note for note in notes if note is not None) or None

    async def tool(self, job: Job, message: McpRequest) -> McpResponse | Response:
        if message.id is None:
            return Response(status_code=202)
        ready = handshake(message=message)
        if ready is not None:
            return ready
        if message.id in job.calls:
            previous, reply = job.calls[message.id]
            return reply if previous == message else Response(status_code=409)
        if message.method == "tools/call" and self.resumable:
            try:
                call = McpCall.model_validate(message.params)
            except ValidationError:
                return McpResponse(id=message.id, error=McpError(code=-32602, message="Invalid parameters"))
            if call.meta is None or call.meta.call_id is None or job.state is None:
                raise HarnessRequestError("A tool call needs a checkpoint and a call ID")
        journal = job.turn.journal
        tools = {tool.permission.name: tool for tool in job.turn.tools}
        position, steps = journal.position, [*journal.pending]
        try:
            response = await respond(request=message, tools=tools, journal=journal, control=job.turn.control)
        except ApprovalPendingError as pending:
            signal = asyncio.Event()
            job.approval = signal
            self.settled.set()
            self.approvals[pending.approval_id] = signal
            try:
                await journal.commit()
                await signal.wait()
            finally:
                job.approval = None
                del self.approvals[pending.approval_id]
            if job.worker is None or self.workers[job.worker].control.state == "revoked":
                raise ControlStoppedError("Worker registration revoked") from pending
            journal.position, journal.pending = position, steps
            response = await respond(request=message, tools=tools, journal=journal, control=job.turn.control)
        if message.method == "tools/call":
            job.calls[message.id] = (message, response)
        return response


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
