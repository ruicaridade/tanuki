from collections.abc import Mapping

from pydantic import TypeAdapter, ValidationError

from tanuki.errors.base import TanukiError
from tanuki.errors.control import ApprovalPendingError, ControlStoppedError
from tanuki.errors.tool import GatewayError
from tanuki.lib.engine.checkpoints import Journal
from tanuki.lib.mcp.executor import ToolExecutor, explain, failure
from tanuki.lib.policy.control import TurnControl
from tanuki.lib.policy.governance import authorize
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.connection import JsonObject
from tanuki.schema.events.bot import ToolOutcome
from tanuki.schema.mcp import McpCall, McpError, McpRequest, McpResponse, McpResult
from tanuki.schema.permission import Decision
from tanuki.tools.toolbox import BoundTool

PROTOCOLS = ("2025-11-25", "2025-06-18", "2025-03-26")
ARGUMENTS = TypeAdapter(JsonObject)
DENIED = "Arguments denied by tool policy"
UNAVAILABLE = "Upstream tool unavailable"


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

    tool = tools.get(call.name)

    if tool is None or journal is None:
        return McpResponse(id=request.id, error=McpError(code=-32602, message="Unknown tool"))

    call_id = (call.meta.call_id if call.meta else None) or str(request.id)
    result = await _run(tool=tool, call=call, call_id=call_id, journal=journal, control=control)
    return McpResponse(id=request.id, result=result)


async def _run(
    tool: BoundTool, call: McpCall, call_id: str, journal: Journal, control: TurnControl | None
) -> McpResult:
    executor = ToolExecutor(tool=tool, journal=journal, control=control)

    try:
        await _require_access(tool=tool)
        arguments = _arguments(tool=tool, call=call)
        decision = await authorize(
            requirements=tool.requirements,
            origin=tool.context.origin,
            db=journal.db,
            bot_id=tool.context.bot.id,
            plugin=tool.plugin,
            binding=tool.binding,
            permission=tool.permission,
            arguments=arguments,
        )

        if decision == Decision.DENY or (decision == Decision.APPROVAL and control is None):
            await executor.report(outcome=ToolOutcome.REFUSED)
            return failure(message=DENIED)

        return await executor.execute(
            call_id=call_id, arguments=arguments, require_approval=decision == Decision.APPROVAL
        )
    except ControlStoppedError, ApprovalPendingError:
        raise
    except GatewayError:
        if tool.permission.external_write:
            raise

        await executor.report(outcome=ToolOutcome.FAILED)
        return failure(message=UNAVAILABLE)
    except (TanukiError, ValidationError) as error:
        await executor.report(outcome=ToolOutcome.REFUSED)
        return explain(error=error)


def _arguments(tool: BoundTool, call: McpCall) -> JsonObject:
    requirements = tool.requirements
    arguments: JsonObject = {**call.arguments, **requirements.enforced, **tool.permission.enforced}

    if requirements.input_model is None:
        return arguments

    parsed = requirements.input_model.model_validate(arguments, strict=True)
    return ARGUMENTS.validate_json(parsed.model_dump_json(by_alias=True, exclude_none=True))


async def _require_access(tool: BoundTool) -> None:
    if tool.permission.level is BotAccessLevel.USE:
        return

    if not tool.context.participants:
        raise ControlStoppedError("A participant is required")

    for user_id in tool.context.participants:
        await tool.access.require(bot=tool.context.bot, user_id=user_id, level=tool.permission.level)
