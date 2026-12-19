import json
from collections.abc import Callable
from contextlib import AsyncExitStack
from dataclasses import dataclass
from pathlib import Path
from typing import override

from pydantic_ai import Agent, ModelResponse, RunContext, ToolCallPart
from pydantic_ai.capabilities import AbstractCapability, Caching, WebFetch
from pydantic_ai.capabilities.abstract import AgentNode, NodeResult
from pydantic_ai.mcp import MCPToolset
from pydantic_ai.messages import ModelMessagesTypeAdapter
from pydantic_ai.models import Model, ModelRequestContext
from pydantic_ai.settings import ModelSettings
from pydantic_ai.usage import UsageLimits
from pydantic_ai.workspaces import LocalWorkspaceBackend
from pydantic_ai_harness import (
    ClearToolResults,
    FileSystem,
    Planning,
    Shell,
    Skills,
    SubAgents,
    SummarizingCompaction,
    TieredCompaction,
)
from tanuki_protocol.turns import HarnessResult, TurnUsage

from tanuki_runtime.app import Channel, HarnessPlugin
from tanuki_runtime.plugins.harnesses.transcript import transcript
from tanuki_runtime.plugins.workspaces.local import LocalWorkspace, WorkspacePlugin
from tanuki_runtime.skills import materialize
lazy from tanuki_runtime.plugins.workspaces.code_interpreter import Interpreter

type ModelFactory = Callable[[str, str], tuple[Model, ModelSettings]]


@dataclass
class Accounting(AbstractCapability[None]):
    channel: Channel

    @override
    async def before_model_request(
        self, ctx: RunContext[None], request_context: ModelRequestContext
    ) -> ModelRequestContext:
        await self.channel.send(kind="request")
        return request_context

    @override
    async def after_model_request(
        self, ctx: RunContext[None], *, request_context: ModelRequestContext, response: ModelResponse
    ) -> ModelResponse:
        usage = response.usage
        await self.channel.send(
            kind="usage.updated",
            usage=TurnUsage(
                requests=1,
                input_tokens=usage.input_tokens,
                output_tokens=usage.output_tokens,
                cache_read_tokens=usage.cache_read_tokens,
                cache_write_tokens=usage.cache_write_tokens,
                tool_calls=sum(isinstance(part, ToolCallPart) for part in response.parts),
                cost_usd=None,
            ),
        )
        return response


@dataclass
class Steering(AbstractCapability[None]):
    channel: Channel

    @override
    async def after_node_run(
        self, ctx: RunContext[None], *, node: AgentNode[None], result: NodeResult[None]
    ) -> NodeResult[None]:
        receipt = await self.channel.send(kind="steer")
        if receipt.steering:
            ctx.enqueue(*receipt.steering)
        return result


def capabilities(channel: Channel) -> list[AbstractCapability[None]]:
    builtin = channel.assignment.builtin_tools
    items: list[AbstractCapability[None]] = [
        Steering(channel=channel),
        Caching(),
        TieredCompaction(tiers=[ClearToolResults(), SummarizingCompaction()], target_fraction=0.7),
    ]
    if "web_fetch" in builtin:
        items.append(WebFetch(native=False, local=True))
    if "todo_write" in builtin:
        items.append(Planning())
    if "subagent" in builtin:
        items.append(SubAgents(include_self=True, max_depth=1))
    if "shell" in builtin:
        items.append(Shell(tools=("run_command", "start_command", "check_command", "stop_command")))
    grants = {
        "read": ("read_file", "list_directory", "search_files", "find_files", "file_info"),
        "write": ("write_file", "create_directory"),
        "edit": ("edit_file",),
    }
    files = tuple(name for key, names in grants.items() if key in builtin for name in names)
    if files:
        items.append(FileSystem(tools=files))
    return items


class PydanticHarness(HarnessPlugin):
    def __init__(self, *, model: ModelFactory, root: Path | None = None) -> None:
        self.model = model
        self.root = root or Path("workspaces")

    @override
    async def run(self, channel: Channel) -> HarnessResult:
        job = channel.assignment
        async with materialize(job=job) as skills:
            return await self.execute(channel=channel, skills=skills)

    async def execute(self, channel: Channel, skills: Path) -> HarnessResult:
        job = channel.assignment
        model, settings = self.model(job.model, job.thinking)
        history = ModelMessagesTypeAdapter.validate_python(job.state if job.state is not None else [])
        instructions = job.instructions
        if job.output_schema is not None:
            instructions += f"\nReturn only JSON conforming to {json.dumps(job.output_schema)}"
        items = [] if job.isolated else capabilities(channel=channel)
        items.append(Accounting(channel=channel))
        if job.skills and not job.isolated:
            items.append(
                Skills(
                    [str(skills)], workspace=LocalWorkspaceBackend(working_dir=skills.parent), read_files=True
                )
            )
        agent = Agent[None, str](
            model=model,
            model_settings=settings,
            instructions=instructions,
            toolsets=[]
            if job.isolated
            else [
                MCPToolset[None](
                    client=channel.mcp_url, headers=channel.headers, id="tanuki", tool_error_behavior="failed"
                )
            ],
            capabilities=items,
        )
        async with AsyncExitStack() as stack:
            workspace = None
            if job.builtin_tools.intersection({"read", "write", "edit", "shell"}):
                plugin: WorkspacePlugin = LocalWorkspace(root=self.root)
                if job.placement.workspace == "code_interpreter":
                    plugin = Interpreter(identifier="aws.codeinterpreter.v1")
                workspace = await stack.enter_async_context(plugin.open(session=job.session))
            stack.enter_context(agent.parallel_tool_call_execution_mode(mode="sequential"))
            result = await agent.run(
                user_prompt=job.text,
                workspace=workspace,
                message_history=history,
                usage_limits=UsageLimits(request_limit=job.request_limit),
                timeout=job.timeout,
            )

        usage = result.usage
        return HarnessResult(
            output=result.output,
            usage=TurnUsage(
                requests=usage.requests,
                input_tokens=usage.input_tokens,
                output_tokens=usage.output_tokens,
                cache_read_tokens=usage.cache_read_tokens,
                cache_write_tokens=usage.cache_write_tokens,
                tool_calls=usage.tool_calls,
                cost_usd=None,
            ),
            state=ModelMessagesTypeAdapter.dump_python(result.all_messages(), mode="json"),
            messages=transcript(messages=result.new_messages()),
        )
