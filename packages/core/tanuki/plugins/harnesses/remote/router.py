import secrets
from collections.abc import Sequence
from uuid import UUID

from fastapi import APIRouter, Request, Response, status

from tanuki.lib.dependencies import AdminUser
from tanuki.lib.state import Database, EventSinkDep
from tanuki.plugins.harnesses.remote.dispatcher import Dispatcher
from tanuki.plugins.harnesses.remote.errors import TransferNotFoundError, WorkerCredentialError
from tanuki.plugins.harnesses.remote.files import FILE_LIMIT
from tanuki.plugins.harnesses.remote.lease import Lease
from tanuki.plugins.harnesses.remote.receipts import FinalReceipts
from tanuki.plugins.harnesses.remote.schema import RuntimePool, WorkerDetail, WorkerUpdate
from tanuki.schema.events.control import WorkerUpdated
from tanuki.schema.mcp import McpRequest, McpResponse
from tanuki_protocol.runtime import (
    Assignment,
    FileOutcome,
    FileRequest,
    Receipt,
    Registration,
    RuntimeEvent,
)

EVENT_LIMIT = 32 * 1024 * 1024


def _authorized(request: Request, token: str) -> bool:
    return "origin" not in request.headers and secrets.compare_digest(
        request.headers.get("authorization", "").encode(), f"Bearer {token}".encode()
    )


def create_router(
    *, dispatcher: Dispatcher, pools: Sequence[RuntimePool], finals: FinalReceipts
) -> APIRouter:
    router = APIRouter()

    def get_pool(request: Request) -> RuntimePool:
        for pool in pools:
            if _authorized(request=request, token=pool.token.get_secret_value()):
                return pool

        raise WorkerCredentialError()

    def get_lease(request: Request, execution: UUID) -> Lease:
        lease = dispatcher.find_lease(execution=execution)

        if lease is None or lease.closed or not _authorized(request=request, token=lease.token):
            raise WorkerCredentialError()

        return lease

    @router.post("/claim", response_model=Assignment)
    async def claim(request: Request, registration: Registration) -> Assignment | Response:
        assignment = await dispatcher.claim(pool=get_pool(request=request), registration=registration)
        return assignment or Response(status_code=status.HTTP_204_NO_CONTENT)

    @router.post("/{execution}/events", max_body_size=EVENT_LIMIT)
    async def report_event(request: Request, execution: UUID, event: RuntimeEvent) -> Receipt:
        final = finals.find(execution=execution, event=event)

        if final is not None and _authorized(request=request, token=final.token):
            return final.receipt

        return await get_lease(request=request, execution=execution).report(event=event)

    @router.post("/{execution}/mcp", response_model=McpResponse, response_model_exclude_none=True)
    async def call_tool(request: Request, execution: UUID, message: McpRequest) -> McpResponse | Response:
        response = await get_lease(request=request, execution=execution).call(request=message)
        return response or Response(status_code=status.HTTP_202_ACCEPTED)

    @router.post("/{execution}/files", response_model=FileRequest)
    async def next_file(
        request: Request, execution: UUID, outcome: FileOutcome | None = None
    ) -> FileRequest | Response:
        lease = get_lease(request=request, execution=execution)
        pending = await lease.files.next_request(outcome=outcome)
        return pending or Response(status_code=status.HTTP_204_NO_CONTENT)

    @router.get("/{execution}/files/{identifier}")
    async def send_file(request: Request, execution: UUID, identifier: UUID) -> Response:
        transfer = get_lease(request=request, execution=execution).files.find(identifier=identifier)

        if transfer is None or transfer.request.operation != "write":
            raise TransferNotFoundError()

        return Response(content=transfer.content, media_type="application/octet-stream")

    @router.put("/{execution}/files/{identifier}", max_body_size=FILE_LIMIT)
    async def receive_file(request: Request, execution: UUID, identifier: UUID) -> Response:
        transfer = get_lease(request=request, execution=execution).files.find(identifier=identifier)

        if transfer is None or transfer.request.operation != "read":
            raise TransferNotFoundError()

        content = await request.body()

        if not transfer.answer.done():
            transfer.answer.set_result(content)

        return Response(status_code=status.HTTP_204_NO_CONTENT)

    @router.get("/workers")
    async def list_workers(user: AdminUser, db: Database) -> list[WorkerDetail]:
        workers = dispatcher.list_workers()
        await db.commit()
        return workers

    @router.patch("/workers/{identifier}", response_model=None)
    async def update_worker(
        identifier: UUID, body: WorkerUpdate, user: AdminUser, db: Database, events: EventSinkDep
    ) -> Response:
        worker = dispatcher.get_worker(identifier=identifier)
        await events.emit(
            event=WorkerUpdated(
                worker=identifier,
                runtime=dispatcher.profile.name,
                harness=dispatcher.profile.harness,
                user_id=user.id,
                state=body.state,
            )
        )
        await db.commit()
        dispatcher.update_worker(worker=worker, state=body.state)
        return Response(status_code=status.HTTP_204_NO_CONTENT)

    return router
