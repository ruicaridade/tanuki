from typing import TYPE_CHECKING, Annotated
from uuid import UUID

from fastapi import Depends
from slack_sdk.web.async_client import AsyncWebClient
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.database import CurrentDatabaseState, Database
from tanuki.lib.harness import CurrentTanukiState
from tanuki.lib.settings import TanukiSettings
from tanuki.models.bot import Bot
from tanuki.models.instruction import Instruction
from tanuki.proto.bot import BotConversationProtocol, BotRegistryProtocol, BotToolProtocol
from tanuki.proto.event import DeliveryRunProtocol, EventIntakeProtocol
from tanuki.proto.harness import HarnessTurnProtocol
from tanuki.proto.health import HealthProbeProtocol
from tanuki.proto.instruction import BotDreamProtocol, BotPromptProtocol, InstructionLogProtocol
from tanuki.proto.slack import SlackAppProtocol, SlackSyncProtocol, SlackWorkspaceProtocol
from tanuki.schema.bot import BotName
from tanuki.services.bot import BotService
from tanuki.services.bot_conversation import BotConversationService
from tanuki.services.bot_prompt import BotPromptService
from tanuki.services.delivery import DeliveryService
from tanuki.services.dream import DreamService
from tanuki.services.dream_model import DreamModelService
from tanuki.services.event import EventService
from tanuki.services.harness_control import HarnessControlService
from tanuki.services.harness_turn import HarnessTurnService
from tanuki.services.health import HealthService
from tanuki.services.instruction import InstructionService
from tanuki.services.secret import SecretService
from tanuki.services.slack import SlackService
from tanuki.services.slack_api import SlackApiService
from tanuki.tools.bot import BotTool
from tanuki.tools.event import EventTool
from tanuki.tools.instruction import InstructionTool
from tanuki.tools.profile import ProfileTool
from tanuki.tools.toolbox import Toolbox

if TYPE_CHECKING:
    from types_aiobotocore_bedrock_agentcore import BedrockAgentCoreClient
    from types_aiobotocore_bedrock_agentcore_control import BedrockAgentCoreControlClient
    from types_aiobotocore_bedrock_runtime import BedrockRuntimeClient


def get_health_service(db: Database, state: CurrentDatabaseState) -> HealthProbeProtocol:
    return HealthService(db=db, migration_heads=state["migration_heads"])


def get_harness_turns(state: CurrentTanukiState) -> HarnessTurnProtocol:
    return HarnessTurnService(client=state["harness_client"])


def build_slack(db: AsyncSession, client: AsyncWebClient, settings: TanukiSettings) -> SlackService:
    return SlackService(
        db=db,
        api=SlackApiService(client=client),
        secrets=SecretService(key=settings.secret_key),
        public_url=settings.public_url,
    )


def build_slack_sync(db: AsyncSession, client: AsyncWebClient, settings: TanukiSettings) -> SlackSyncProtocol:
    return build_slack(db=db, client=client, settings=settings)


def build_bot_registry(
    db: AsyncSession,
    control_client: BedrockAgentCoreControlClient,
    slack_client: AsyncWebClient,
    settings: TanukiSettings,
) -> BotRegistryProtocol:
    provisioner = HarnessControlService(
        client=control_client,
        execution_role_arn=settings.harness_role_arn,
        default_model_id=settings.default_model_id,
        default_model_request_fields=settings.default_model_request_fields,
    )
    return BotService(
        db=db,
        provisioner=provisioner,
        slack=build_slack(db=db, client=slack_client, settings=settings),
        default_model_id=settings.default_model_id,
    )


def build_delivery_runner(
    db: AsyncSession,
    harness_client: BedrockAgentCoreClient,
    control_client: BedrockAgentCoreControlClient,
    slack_client: AsyncWebClient,
    settings: TanukiSettings,
) -> DeliveryRunProtocol:
    registry = build_bot_registry(
        db=db, control_client=control_client, slack_client=slack_client, settings=settings
    )
    toolbox = Toolbox(
        tools=[
            BotTool(db=db, registry=registry),
            ProfileTool(db=db, registry=registry),
            InstructionTool(db=db, instructions=InstructionService(db=db)),
            EventTool(),
        ],
    )
    conversation = BotConversationService(
        registry=registry,
        turns=HarnessTurnService(client=harness_client),
        tools=toolbox,
        prompts=BotPromptService(db=db),
    )
    return DeliveryService(
        db=db,
        conversation=conversation,
        messenger=build_slack(db=db, client=slack_client, settings=settings),
        bot_limit=settings.worker_bot_concurrency,
    )


def build_dreamer(
    db: AsyncSession, client: BedrockRuntimeClient, settings: TanukiSettings
) -> BotDreamProtocol:
    model_id = settings.dream_model_id or settings.default_model_id
    synthesizer = DreamModelService(
        client=client,
        model_id=model_id,
        model_request_fields=settings.default_model_request_fields
        if model_id == settings.default_model_id
        else None,
    )
    return DreamService(db=db, synthesizer=synthesizer)


def get_bot_registry(db: Database, state: CurrentTanukiState) -> BotRegistryProtocol:
    return build_bot_registry(
        db=db,
        control_client=state["control_client"],
        slack_client=state["slack_client"],
        settings=state["settings"],
    )


def get_slack_workspaces(db: Database, state: CurrentTanukiState) -> SlackWorkspaceProtocol:
    return build_slack(db=db, client=state["slack_client"], settings=state["settings"])


def get_slack_apps(db: Database, state: CurrentTanukiState) -> SlackAppProtocol:
    return build_slack(db=db, client=state["slack_client"], settings=state["settings"])


def get_event_intake(db: Database) -> EventIntakeProtocol:
    return EventService(db=db)


def get_instruction_log(db: Database) -> InstructionLogProtocol:
    return InstructionService(db=db)


def get_bot_prompts(db: Database) -> BotPromptProtocol:
    return BotPromptService(db=db)


HealthProbeDep = Annotated[HealthProbeProtocol, Depends(get_health_service)]
BotRegistryDep = Annotated[BotRegistryProtocol, Depends(get_bot_registry)]
HarnessTurnDep = Annotated[HarnessTurnProtocol, Depends(get_harness_turns)]
InstructionLogDep = Annotated[InstructionLogProtocol, Depends(get_instruction_log)]
BotPromptDep = Annotated[BotPromptProtocol, Depends(get_bot_prompts)]
SlackWorkspaceDep = Annotated[SlackWorkspaceProtocol, Depends(get_slack_workspaces)]
SlackAppDep = Annotated[SlackAppProtocol, Depends(get_slack_apps)]
EventIntakeDep = Annotated[EventIntakeProtocol, Depends(get_event_intake)]


def get_bot_tools(db: Database, registry: BotRegistryDep, instructions: InstructionLogDep) -> BotToolProtocol:
    return Toolbox(
        tools=[
            BotTool(db=db, registry=registry),
            ProfileTool(db=db, registry=registry),
            InstructionTool(db=db, instructions=instructions),
        ],
    )


BotToolDep = Annotated[BotToolProtocol, Depends(get_bot_tools)]


async def get_current_bot(name: BotName, registry: BotRegistryDep) -> Bot:
    return await registry.get_bot(name=name)


CurrentBot = Annotated[Bot, Depends(get_current_bot)]


async def get_current_instruction(
    instruction_id: UUID,
    bot: CurrentBot,
    instructions: InstructionLogDep,
) -> Instruction:
    return await instructions.get_instruction(bot=bot, instruction_id=instruction_id)


CurrentInstruction = Annotated[Instruction, Depends(get_current_instruction)]


def get_bot_conversation(
    registry: BotRegistryDep,
    turns: HarnessTurnDep,
    tools: BotToolDep,
    prompts: BotPromptDep,
) -> BotConversationProtocol:
    return BotConversationService(registry=registry, turns=turns, tools=tools, prompts=prompts)


BotConversationDep = Annotated[BotConversationProtocol, Depends(get_bot_conversation)]
