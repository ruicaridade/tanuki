import base64
import json
from collections.abc import Mapping

from pydantic import ValidationError

from tanuki.errors.base import TanukiError
from tanuki.errors.control import ApprovalPendingError, ControlStoppedError
from tanuki.lib.checkpoints import TurnJournal
from tanuki.lib.tool_executor import ToolExecutor
from tanuki.schema.mcp import McpCall, McpContent, McpDefinition, McpError, McpRequest, McpResponse, McpResult
from tanuki.tools.toolbox import BoundTool


def failure(message: str) -> McpResult:
    return McpResult(is_error=True, content=[McpContent(text=message)])


def _error(error: Exception) -> str | None:
    if isinstance(error, (ControlStoppedError, ApprovalPendingError)):
        return None
    if isinstance(error, (TanukiError, ValidationError)):
        return failure(message="Invalid arguments or tool execution failed").model_dump_json()
    return None


async def respond(
    request: McpRequest, tools: Mapping[str, BoundTool], journal: TurnJournal | None
) -> McpResponse:
    if request.method == "tools/list":
        definitions = [
            McpDefinition(
                name=name,
                description=tool.spec.description,
                input_schema=tool.spec.input_model.model_json_schema(),
            ).model_dump(mode="json", by_alias=True)
            for name, tool in tools.items()
        ]
        return McpResponse(id=request.id, result={"tools": definitions})

    if request.method != "tools/call":
        return McpResponse(id=request.id, error=McpError(code=-32601, message="Method not found"))

    try:
        call = McpCall.model_validate(request.params)
    except ValidationError:
        return McpResponse(id=request.id, error=McpError(code=-32602, message="Invalid parameters"))
    selected = tools.get(call.name)
    if selected is None or journal is None:
        return McpResponse(id=request.id, error=McpError(code=-32602, message="Unknown tool"))

    async def invoke() -> McpResult:
        value = await selected.run(arguments=dict(call.arguments))
        if isinstance(value, str):
            return McpResult(content=[McpContent(text=value)])
        return McpResult(
            content=[
                McpContent(
                    type="image", mime_type=value.media_type, data=base64.b64encode(value.data).decode()
                )
            ]
        )

    try:
        result = await ToolExecutor(journal=journal).execute(
            name=call.name,
            call_id=str(request.id),
            arguments=json.dumps(call.arguments, sort_keys=True),
            external_write=selected.spec.external_write,
            invoke=invoke,
            encode=lambda result: result.model_dump_json(),
            decode=McpResult.model_validate_json,
            failure=_error,
        )
    except ControlStoppedError, ApprovalPendingError:
        raise
    except (TanukiError, ValidationError) as error:
        saved = _error(error=error)
        if saved is None:
            raise
        result = McpResult.model_validate_json(saved)

    return McpResponse(id=request.id, result=result)
