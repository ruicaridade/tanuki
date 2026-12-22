import base64
import json
from uuid import UUID

from mcp.types import ImageContent, TextContent
from pydantic import ValidationError

from tanuki.errors.base import TanukiError
from tanuki.errors.control import ApprovalPendingError, ControlStoppedError
from tanuki.errors.tool import GatewayError
from tanuki.lib.engine.checkpoints import OPERATION, Journal
from tanuki.lib.policy.control import TurnControl
from tanuki.schema.connection import JsonObject
from tanuki.schema.events.bot import BotToolCalled, ToolOutcome
from tanuki.schema.mcp import McpResult
from tanuki.tools.toolbox import BoundTool


def failure(message: str) -> McpResult:
    return McpResult(is_error=True, content=[TextContent(type="text", text=message)])


def explain(error: TanukiError | ValidationError) -> McpResult:
    if isinstance(error, TanukiError):
        return failure(message=str(error))

    problems = [
        f"{'.'.join(str(part) for part in item['loc']) or 'arguments'}: {item['msg']}"
        for item in error.errors(include_url=False, include_context=False, include_input=False)
    ]
    return failure(message="; ".join(problems))


class ToolExecutor:
    def __init__(self, *, tool: BoundTool, journal: Journal, control: TurnControl | None) -> None:
        self.tool = tool
        self.journal = journal
        self.control = control

    async def execute(self, call_id: str, arguments: JsonObject, require_approval: bool) -> McpResult:
        journal = self.journal
        permission = self.tool.permission
        step = journal.next_step(name=f"tool:{permission.name}:{call_id}")

        if (saved := journal.recorded.get(step)) is not None:
            return McpResult.model_validate_json(saved)

        if self.control is not None:
            await self.control.authorize(
                step=step,
                tool=permission.name,
                arguments=json.dumps(arguments, sort_keys=True),
                require_approval=require_approval,
            )

        operation_id = await journal.reserve(step=step) if permission.external_write else None

        with OPERATION.set(operation_id):
            try:
                async with journal.db.begin_nested():
                    result = await self._invoke(arguments=arguments)
            except ControlStoppedError, ApprovalPendingError, GatewayError:
                raise
            except (TanukiError, ValidationError) as error:
                result = explain(error=error)

        await self.report(
            outcome=ToolOutcome.FAILED if result.is_error else ToolOutcome.COMPLETED,
            operation_id=operation_id,
        )

        if permission.external_write:
            await journal.finish(step=step, result=result.model_dump_json())
        else:
            await journal.save(step=step, result=result.model_dump_json())

        return result

    async def report(self, outcome: ToolOutcome, operation_id: UUID | None = None) -> None:
        context = self.tool.context
        await context.events.emit(
            event=BotToolCalled(
                bot_id=context.bot.id,
                plugin=self.tool.plugin,
                tool=self.tool.permission.name,
                external_write=self.tool.permission.external_write,
                outcome=outcome,
                operation_id=operation_id,
            )
        )

    async def _invoke(self, arguments: JsonObject) -> McpResult:
        value = await self.tool.run(arguments=arguments)

        if isinstance(value, str):
            return McpResult(content=[TextContent(type="text", text=value)])

        if not isinstance(value, McpResult):
            data = base64.b64encode(value.data).decode()
            return McpResult(content=[ImageContent(type="image", mime_type=value.media_type, data=data)])

        receipt = self.tool.requirements.receipt

        if receipt is not None and not value.is_error:
            try:
                await self.tool.context.events.emit(event=receipt(arguments, value))
            except Exception as error:
                raise GatewayError("Could not record upstream result") from error

        return value
