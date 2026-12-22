import json
from collections.abc import Callable, Mapping
from contextlib import AbstractAsyncContextManager, nullcontext
from dataclasses import dataclass, field
from pathlib import Path
from types import MappingProxyType
from typing import Any, override

from genai_prices.types import ModelPrice
from pydantic import BaseModel, ConfigDict, Field, JsonValue
from pydantic_ai import (
    Agent,
    ModelMessage,
    ModelRequestNode,
    ModelResponse,
    RunContext,
    ToolCallPart,
    ToolDefinition,
)
from pydantic_ai.capabilities import AbstractCapability, Caching, WebFetch
from pydantic_ai.capabilities.abstract import (
    AgentNode,
    NodeResult,
    ValidatedToolArgs,
    WrapToolExecuteHandler,
)
from pydantic_ai.exceptions import (
    ModelQuotaExceededError,
    ModelRequestRejectedError,
    UsageLimitExceeded,
    UserError,
)
from pydantic_ai.mcp import CallToolFunc, MCPToolset, ToolResult
from pydantic_ai.messages import ModelMessagesTypeAdapter
from pydantic_ai.models import Model, ModelRequestContext
from pydantic_ai.settings import ModelSettings
from pydantic_ai.usage import RunUsage, UsageLimits
from pydantic_ai.workspaces import LocalWorkspaceBackend, WorkspaceBackend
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

from tanuki_protocol.isolation import Placement
from tanuki_protocol.runtime import CALL_ID_META, BotThinking
from tanuki_protocol.turns import HarnessResult, TurnUsage
from tanuki_runtime.app import Channel
from tanuki_runtime.files import share
from tanuki_runtime.plugins.harnesses.base import PortableHarness
from tanuki_runtime.plugins.harnesses.transcript import transcript
from tanuki_runtime.plugins.models.pricing import Pricing
from tanuki_runtime.plugins.workspaces.base import WorkspacePlugin
from tanuki_runtime.plugins.workspaces.files import BackendFiles
from tanuki_runtime.skills import materialize

type ModelFactory = Callable[[str, BotThinking], tuple[Model, ModelSettings]]
PERMANENT = (UserError, UsageLimitExceeded, ModelRequestRejectedError, ModelQuotaExceededError)
MANAGED = "tanuki_managed"
INTERRUPTED = (
    "The worker was interrupted before this call finished, and the call was not repeated. It may have run "
    "partly or completely, including any tools it called itself. Check what already happened before you "
    "repeat any of it."
)
RESUMED = (
    "\nThis turn resumed after an interruption. Files and processes from earlier in the turn may be missing. "
    "Check that they still exist before you rely on them."
)


class Snapshot(BaseModel):
    model_config = ConfigDict(ser_json_bytes="base64", val_json_bytes="base64")

    messages: list[ModelMessage]
    usage: RunUsage = Field(default_factory=RunUsage)
    runs: frozenset[str] = frozenset()


def unfinished_calls(messages: list[ModelMessage]) -> set[str]:
    last = messages[-1] if messages else None
    return {call.tool_call_id for call in last.tool_calls} if isinstance(last, ModelResponse) else set()


@dataclass
class Checkpoints(AbstractCapability[None]):
    channel: Channel
    snapshot: Snapshot
    interrupted: set[str] = field(init=False)

    def __post_init__(self) -> None:
        self.interrupted = unfinished_calls(messages=self.snapshot.messages)

    @override
    async def before_model_request(
        self, ctx: RunContext[None], request_context: ModelRequestContext
    ) -> ModelRequestContext:
        await self.save(ctx=ctx)
        return request_context

    @override
    async def after_node_run(
        self, ctx: RunContext[None], *, node: AgentNode[None], result: NodeResult[None]
    ) -> NodeResult[None]:
        if isinstance(node, ModelRequestNode) and unfinished_calls(messages=ctx.messages):
            await self.save(ctx=ctx)
        return result

    @override
    async def wrap_tool_execute(
        self,
        ctx: RunContext[None],
        *,
        call: ToolCallPart,
        tool_def: ToolDefinition,
        args: ValidatedToolArgs,
        handler: WrapToolExecuteHandler,
    ) -> Any:
        if call.tool_call_id in self.interrupted:
            self.interrupted.remove(call.tool_call_id)
            if not (tool_def.metadata or {}).get(MANAGED):
                return INTERRUPTED
        return await handler(args)

    async def save(self, ctx: RunContext[None]) -> None:
        runs = self.snapshot.runs if ctx.run_id is None else self.snapshot.runs | {ctx.run_id}
        snapshot = Snapshot(messages=ctx.messages, usage=ctx.usage, runs=runs)
        await self.channel.send(kind="checkpoint", checkpoint=snapshot.model_dump(mode="json"))


async def identify_call(
    ctx: RunContext[None], call_tool: CallToolFunc, name: str, arguments: dict[str, JsonValue]
) -> ToolResult:
    metadata = None if ctx.tool_call_id is None else {CALL_ID_META: ctx.tool_call_id}
    return await call_tool(name, arguments, metadata=metadata)


@dataclass
class Accounting(AbstractCapability[None]):
    channel: Channel
    pricing: Pricing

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
                cost_usd=self.pricing.cost(model=self.channel.assignment.model, response=response),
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
        if not isinstance(result, ModelRequestNode):
            return result

        receipt = await self.channel.send(kind="steer")
        if receipt.steering:
            ctx.enqueue(*receipt.steering)
        return result


def capabilities(channel: Channel) -> list[AbstractCapability[None]]:
    builtin = channel.assignment.builtin_tools
    items: list[AbstractCapability[None]] = [
        Caching(),
        TieredCompaction(tiers=[ClearToolResults(), SummarizingCompaction()], target_fraction=0.7),
    ]
    if "web_fetch" in builtin:
        items.append(WebFetch(native=False, local=True))
    if "todo_write" in builtin:
        items.append(Planning())
    if "subagent" in builtin:
        items.append(SubAgents(include_self=True, max_depth=2))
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


class PydanticHarness(PortableHarness):
    def __init__(
        self,
        *,
        model: ModelFactory,
        workspace: WorkspacePlugin,
        prices: Mapping[str, ModelPrice] = MappingProxyType({}),
    ) -> None:
        self.model = model
        self.workspace = workspace
        self.pricing = Pricing(prices=prices)

    @override
    def supports_workspace(self, placement: Placement) -> bool:
        return self.workspace.supports(placement=placement)

    @override
    async def run(self, channel: Channel) -> HarnessResult:
        job = channel.assignment
        async with materialize(job=job) as skills, self.open_workspace(channel=channel) as workspace:
            files = None if workspace is None else BackendFiles(backend=workspace)
            async with share(channel=channel, files=files) as instructions:
                try:
                    return await self.execute(
                        channel=channel, skills=skills, workspace=workspace, instructions=instructions
                    )
                except PERMANENT:
                    await channel.send(kind="failed")
                    raise

    def open_workspace(self, channel: Channel) -> AbstractAsyncContextManager[WorkspaceBackend | None]:
        job = channel.assignment
        return self.workspace.open(session=job.session) if job.workspace else nullcontext()

    async def execute(
        self, *, channel: Channel, skills: Path, workspace: WorkspaceBackend | None, instructions: str
    ) -> HarnessResult:
        job = channel.assignment
        model, settings = self.model(job.model, job.thinking)
        resumed = None if job.resume is None else Snapshot.model_validate(job.resume)
        history = (
            ModelMessagesTypeAdapter.validate_python(job.state if job.state is not None else [])
            if resumed is None
            else resumed.messages
        )
        snapshot = resumed or Snapshot(messages=[])
        if job.output_schema is not None:
            instructions += f"\nReturn only JSON conforming to {json.dumps(job.output_schema)}"
        if resumed is not None and workspace is not None:
            instructions += RESUMED
        items = [] if job.isolated else capabilities(channel=channel)
        root: list[AbstractCapability[None]] = [] if job.isolated else [Steering(channel=channel)]
        root.append(Checkpoints(channel=channel, snapshot=snapshot))
        items.append(Accounting(channel=channel, pricing=self.pricing))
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
                    client=channel.mcp_url,
                    headers=channel.headers,
                    id="tanuki",
                    tool_error_behavior="failed",
                    process_tool_call=identify_call,
                ).with_metadata(**{MANAGED: True})
            ],
            capabilities=items,
        )
        with agent.parallel_tool_call_execution_mode(mode="sequential"):
            result = await agent.run(
                user_prompt=job.text if resumed is None else None,
                workspace=workspace,
                message_history=history,
                capabilities=root,
                usage=snapshot.usage,
                usage_limits=UsageLimits(request_limit=job.request_limit),
                timeout=job.timeout,
            )

        usage = result.usage
        messages = result.all_messages()
        recent = result.new_messages()
        earlier = [
            message for message in messages[: len(messages) - len(recent)] if message.run_id in snapshot.runs
        ]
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
            state=ModelMessagesTypeAdapter.dump_python(messages, mode="json"),
            messages=transcript(messages=[*earlier, *recent]),
        )
