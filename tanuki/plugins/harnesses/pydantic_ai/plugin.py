from abc import abstractmethod
from typing import ClassVar, override

from pydantic_ai import Agent
from pydantic_ai.exceptions import ModelRequestRejectedError, UnexpectedModelBehavior
from pydantic_ai.messages import ModelMessagesTypeAdapter
from pydantic_ai.usage import UsageLimits
from pydantic_ai.workspaces import LocalWorkspaceBackend, SupportsFilesystem, Workspace, WorkspaceError
from pydantic_ai.workspaces import WorkspaceBackend as AgentBackend

from tanuki.errors.bot import StructuredOutputError
from tanuki.errors.harness import HarnessRequestError
from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.harness import HarnessTurn
from tanuki.lib.plugin import HarnessPlugin, ModelPlugin
from tanuki.lib.workspace import LocalDirectory
from tanuki.plugins.harnesses.pydantic_ai.agent_builder import RESERVED_SKILL_NAMES, build_agent
from tanuki.plugins.harnesses.pydantic_ai.checkpoints import CheckpointModel
from tanuki.plugins.harnesses.pydantic_ai.model import BotModel
from tanuki.plugins.harnesses.pydantic_ai.transcript import transcript
from tanuki.plugins.harnesses.pydantic_ai.workspace import CommandBackend
from tanuki.proto import SupportsCommands, WorkspaceBackend, WorkspaceFiles
from tanuki.schema.base import Schema
from tanuki.schema.bot import BotThinking
from tanuki.schema.harness import HarnessResult


class AgentFiles(Workspace):
    @property
    def error(self) -> type[Exception]:
        return WorkspaceError


def _backend(backend: WorkspaceBackend) -> AgentBackend:
    if isinstance(backend, LocalDirectory):
        return LocalWorkspaceBackend(working_dir=backend.path)
    if isinstance(backend, SupportsCommands) and not isinstance(backend, SupportsFilesystem):
        return CommandBackend(backend=backend)
    if isinstance(backend, AgentBackend):
        return backend
    raise PluginRegistrationError("workspace is incompatible with PydanticAI")


class PydanticAIPlugin(HarnessPlugin):
    name: ClassVar[str] = "pydantic_ai"
    reserved_skill_names: ClassVar[frozenset[str]] = RESERVED_SKILL_NAMES
    accepts_legacy_history: ClassVar[bool] = True

    @override
    def files(self, backend: WorkspaceBackend) -> WorkspaceFiles:
        return AgentFiles(_backend(backend=backend))

    @override
    async def run(self, turn: HarnessTurn) -> HarnessResult:
        provider = turn.model.provider
        if not isinstance(provider, PydanticAIModelPlugin):
            raise PluginRegistrationError("PydanticAI requires a PydanticAI model provider")

        choice = turn.model.choice
        selected = provider.model(model_id=choice.model_id, thinking=turn.context.bot.config.thinking)
        try:
            if turn.isolated:
                return await _isolated(turn=turn, selected=selected)

            history = ModelMessagesTypeAdapter.validate_python(turn.state if turn.state is not None else [])
            agent = build_agent(turn=turn, selected=selected)
            with agent.parallel_tool_call_execution_mode(mode="sequential"):
                result = await agent.run(
                    user_prompt=turn.text,
                    message_history=history,
                    workspace=_backend(backend=turn.workspace) if turn.workspace is not None else None,
                    usage_limits=UsageLimits(request_limit=turn.request_limit),
                    timeout=turn.timeout,
                )
            return HarnessResult(
                output=result.output,
                usage=turn.total_usage(),
                state=ModelMessagesTypeAdapter.dump_python(result.all_messages(), mode="json"),
                messages=transcript(messages=result.new_messages()),
            )
        except (ModelRequestRejectedError, UnexpectedModelBehavior) as error:
            raise HarnessRequestError(str(error)) from error


class PydanticAIModelPlugin(ModelPlugin):
    harness: ClassVar[type[HarnessPlugin]] = PydanticAIPlugin

    @abstractmethod
    def model(self, model_id: str, thinking: BotThinking) -> BotModel: ...


async def _isolated(turn: HarnessTurn, selected: BotModel) -> HarnessResult:
    agent = Agent[None, str | Schema](
        output_type=turn.output_type or str,
        retries=0,
        model=CheckpointModel(wrapped=selected.model, turn=turn),
        model_settings=selected.settings,
        instructions=turn.instructions,
    )
    try:
        response = await agent.run(
            user_prompt=turn.text, usage_limits=UsageLimits(request_limit=1), timeout=turn.timeout
        )
    except UnexpectedModelBehavior as error:
        if turn.output_type is None:
            raise
        turn.journal.check_replay()
        raise StructuredOutputError(usage=turn.total_usage()) from error

    output = response.output if isinstance(response.output, str) else response.output.model_dump_json()
    return HarnessResult(output=output, usage=turn.total_usage())
