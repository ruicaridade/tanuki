from pydantic import ValidationError

from tanuki.errors.control import ApprovalPendingError, ControlStoppedError
from tanuki.errors.harness import HarnessRequestError
from tanuki.lib.mcp.server import handshake, respond
from tanuki.lib.turns.harness import HarnessTurn
from tanuki.plugins.harnesses.remote.errors import MessageConflictError
from tanuki.plugins.harnesses.remote.lease import Lease
from tanuki.plugins.harnesses.remote.record import TurnRecord
from tanuki.schema.mcp import McpCall, McpError, McpRequest, McpResponse


class ToolCalls:
    def __init__(self, *, turn: HarnessTurn, lease: Lease, record: TurnRecord) -> None:
        self.turn = turn
        self.lease = lease
        self.record = record
        self._tools = {tool.permission.name: tool for tool in turn.tools}
        self._answered: dict[str | int, tuple[McpRequest, McpResponse]] = {}

    async def answer(self, request: McpRequest) -> McpResponse | None:
        if request.id is None:
            return None

        if (ready := handshake(message=request)) is not None:
            return ready

        if request.id in self._answered:
            previous, response = self._answered[request.id]

            if previous != request:
                raise MessageConflictError()

            return response

        if request.method != "tools/call":
            return await self._respond(request=request)

        try:
            call = McpCall.model_validate(request.params)
        except ValidationError:
            return McpResponse(id=request.id, error=McpError(code=-32602, message="Invalid parameters"))

        if self.record.resumable and not self._repeatable(call=call):
            raise HarnessRequestError("A tool call needs a checkpoint and a call ID")

        response = await self._run(request=request)
        self._answered[request.id] = (request, response)
        return response

    def _repeatable(self, call: McpCall) -> bool:
        return self.record.state is not None and call.meta is not None and call.meta.call_id is not None

    async def _run(self, request: McpRequest) -> McpResponse:
        journal = self.turn.journal
        before = journal.mark()

        try:
            return await self._respond(request=request)
        except ApprovalPendingError as pending:
            with self.lease.pause(approval_id=pending.approval_id) as settled:
                await journal.commit()
                await settled.wait()

            if self.lease.closed:
                raise ControlStoppedError("Worker registration revoked") from pending

        journal.rewind(mark=before)
        return await self._respond(request=request)

    async def _respond(self, request: McpRequest) -> McpResponse:
        return await respond(
            request=request, tools=self._tools, journal=self.turn.journal, control=self.turn.control
        )
