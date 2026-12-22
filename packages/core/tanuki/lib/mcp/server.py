import base64
import json
from collections.abc import Mapping

from mcp.types import ImageContent, TextContent
from pydantic import TypeAdapter, ValidationError

from tanuki.errors.base import TanukiError
from tanuki.errors.control import ApprovalPendingError, ControlStoppedError
from tanuki.errors.tool import GatewayError
from tanuki.lib.engine.checkpoints import Journal
from tanuki.lib.policy.control import TurnControl
from tanuki.lib.policy.governance import authorize
from tanuki.lib.policy.tool_executor import ToolExecutor
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.connection import JsonObject
from tanuki.schema.mcp import McpCall, McpError, McpRequest, McpResponse, McpResult
from tanuki.schema.permission import Decision
from tanuki.tools.toolbox import BoundTool

PROTOCOLS = ("2025-11-25", "2025-06-18", "2025-03-26")
ARGUMENTS = TypeAdapter(JsonObject)


def handshake(message: McpRequest) -> McpResponse | None:
    if message.method == "initialize":
        version = message.params.get("protocolVersion")
        return McpResponse(
            id=message.id,
            result={
                "protocolVersion": version if version in PROTOCOLS else PROTOCOLS[0],
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "tanuki", "version": "1.0"},
            },
        )

    if message.method == "ping":
        return McpResponse(id=message.id, result={})

    return None


def failure(message: str) -> McpResult:
    return McpResult(is_error=True, content=[TextContent(type="text", text=message)])


def _error(error: Exception) -> str | None:
    if isinstance(error, (ControlStoppedError, ApprovalPendingError, GatewayError)):
        return None
    if isinstance(error, (TanukiError, ValidationError)):
        return failure(message="Invalid arguments or tool execution failed").model_dump_json()
    return None


async def respond(
    request: McpRequest,
    tools: Mapping[str, BoundTool],
    journal: Journal | None,
    control: TurnControl | None = None,
) -> McpResponse:
    if request.method == "tools/list":
        definitions = [tool.definition.model_dump(mode="json", by_alias=True) for tool in tools.values()]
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

    permission = selected.permission
    requirements = selected.requirements
    arguments: JsonObject = {**call.arguments, **requirements.enforced, **permission.enforced}

    async def invoke() -> McpResult:
        return await _invoke(selected=selected, arguments=arguments)

    try:
        await _require_access(selected=selected)

        if requirements.input_model is not None:
            arguments = ARGUMENTS.validate_json(
                requirements.input_model.model_validate(arguments, strict=True).model_dump_json(
                    by_alias=True, exclude_none=True
                )
            )
        decision = await authorize(
            requirements=requirements,
            origin=selected.context.origin,
            db=journal.db,
            bot_id=selected.context.bot.id,
            plugin=selected.plugin,
            binding=selected.binding,
            permission=permission,
            arguments=arguments,
        )
        if decision == Decision.DENY or (decision == Decision.APPROVAL and control is None):
            return McpResponse(id=request.id, result=failure(message="Arguments denied by tool policy"))

        result = await ToolExecutor(journal=journal, control=control).execute(
            name=call.name,
            call_id=(call.meta.call_id if call.meta else None) or str(request.id),
            arguments=json.dumps(arguments, sort_keys=True),
            external_write=permission.external_write,
            require_approval=decision == Decision.APPROVAL,
            invoke=invoke,
            encode=lambda result: result.model_dump_json(),
            decode=McpResult.model_validate_json,
            failure=_error,
        )
    except ControlStoppedError, ApprovalPendingError:
        raise
    except GatewayError:
        if permission.external_write:
            raise
        result = failure(message="Upstream tool unavailable")
    except (TanukiError, ValidationError) as error:
        saved = _error(error=error)
        if saved is None:
            raise
        result = McpResult.model_validate_json(saved)

    return McpResponse(id=request.id, result=result)


async def _invoke(selected: BoundTool, arguments: JsonObject) -> McpResult:
    requirements = selected.requirements
    value = await selected.run(arguments=arguments)
    if isinstance(value, McpResult):
        if not value.is_error and requirements.receipt is not None:
            try:
                event = requirements.receipt(arguments, value)
                await selected.context.events.emit(event=event)
            except Exception as error:
                raise GatewayError("Could not record upstream result") from error
        return value
    if isinstance(value, str):
        return McpResult(content=[TextContent(type="text", text=value)])
    return McpResult(
        content=[
            ImageContent(type="image", mime_type=value.media_type, data=base64.b64encode(value.data).decode())
        ]
    )


async def _require_access(selected: BoundTool) -> None:
    if selected.permission.level is BotAccessLevel.USE:
        return
    if not selected.context.participants:
        raise ControlStoppedError("A participant is required")
    for user_id in selected.context.participants:
        await selected.access.require(
            bot=selected.context.bot, user_id=user_id, level=selected.permission.level
        )
