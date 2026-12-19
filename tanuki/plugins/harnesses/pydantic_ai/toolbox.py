from collections.abc import Awaitable, Callable

from pydantic import ValidationError
from pydantic_ai import RunContext
from pydantic_ai import Tool as AgentTool
from pydantic_ai.exceptions import ModelRetry, ToolFailed
from pydantic_ai.mcp import MCPToolset
from pydantic_ai.messages import BinaryContent
from pydantic_ai.tools import ToolDefinition
from pydantic_ai.toolsets import AbstractToolset, FunctionToolset

from tanuki.errors.base import TanukiError
from tanuki.lib.harness import HarnessTurn
from tanuki.lib.plugin import McpServer
from tanuki.plugins.harnesses.pydantic_ai.optional import OptionalToolset
from tanuki.schema.tool import ToolImage
from tanuki.tools.toolbox import BoundTool


def toolsets(turn: HarnessTurn) -> list[AbstractToolset[None]]:
    tools = [
        AgentTool[None].from_schema(
            function=_runner(tool=tool),
            name=tool.spec.name,
            description=tool.spec.description,
            json_schema=tool.spec.input_model.model_json_schema(),
        )
        for tool in turn.tools
    ]
    return [FunctionToolset[None](tools=tools), *(_server(server=server) for server in turn.servers)]


def _server(server: McpServer) -> AbstractToolset[None]:
    def allowed(context: RunContext[None], definition: ToolDefinition) -> bool:
        if server.read_prefixes:
            return definition.name.startswith(server.read_prefixes)
        return definition.annotations is not None and definition.annotations.read_only is True

    toolset = (
        MCPToolset[None](server.url, id=server.prefix, http_client=server.client)
        if server.client is not None
        else MCPToolset[None](
            client=server.url,
            id=server.prefix,
            auth=server.token.get_secret_value() if server.token is not None else None,
            headers=dict(server.headers),
            tool_error_behavior="failed",
        )
    )
    return OptionalToolset(wrapped=toolset.filtered(allowed).prefixed(server.prefix), source=server.prefix)


def _runner(tool: BoundTool) -> Callable[..., Awaitable[str | BinaryContent]]:
    async def run(**arguments: object) -> str | BinaryContent:
        try:
            result = await tool.run(arguments=arguments)
        except ValidationError as error:
            raise ModelRetry(str(error)) from error
        except TanukiError as error:
            raise ToolFailed(str(error)) from error
        if isinstance(result, ToolImage):
            return BinaryContent(data=result.data, media_type=result.media_type)
        return result

    return run
