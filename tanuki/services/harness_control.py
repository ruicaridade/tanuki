from typing import TYPE_CHECKING, override

from botocore.exceptions import BotoCoreError, ClientError

from tanuki.errors.harness import HarnessProvisionError
from tanuki.models.bot import Bot
from tanuki.proto.harness import HarnessProvisionProtocol
from tanuki.schema.bot import BotTool
from tanuki.schema.harness import HarnessState
from tanuki.tools.toolbox import describe_tools

if TYPE_CHECKING:
    from types_aiobotocore_bedrock_agentcore_control import BedrockAgentCoreControlClient
    from types_aiobotocore_bedrock_agentcore_control.type_defs import HarnessToolTypeDef

HARNESS_PREFIX = "tanuki_"
MISSING_RESOURCE = "ResourceNotFoundException"


class HarnessControlService(HarnessProvisionProtocol):
    def __init__(self, client: BedrockAgentCoreControlClient, execution_role_arn: str | None) -> None:
        self.client = client
        self.execution_role_arn = execution_role_arn

    @override
    async def create_harness(self, bot: Bot) -> HarnessState:
        execution_role_arn = self._require_role()

        try:
            response = await self.client.create_harness(
                harnessName=f"{HARNESS_PREFIX}{bot.id.hex}",
                executionRoleArn=execution_role_arn,
                model={"bedrockModelConfig": {"modelId": bot.model_id}},
                systemPrompt=[{"text": bot.soul}],
                tools=_build_tools(bot=bot),
                allowedTools=["*"],
                memory={"managedMemoryConfiguration": {"strategies": ["SEMANTIC", "SUMMARIZATION"]}},
            )
        except (BotoCoreError, ClientError) as error:
            raise HarnessProvisionError(reason=str(error)) from error

        return HarnessState.model_validate(response["harness"])

    @override
    async def update_harness(self, bot: Bot) -> HarnessState:
        execution_role_arn = self._require_role()
        harness_id = _require_harness(bot=bot)

        try:
            response = await self.client.update_harness(
                harnessId=harness_id,
                executionRoleArn=execution_role_arn,
                model={"bedrockModelConfig": {"modelId": bot.model_id}},
                systemPrompt=[{"text": bot.soul}],
                tools=_build_tools(bot=bot),
                allowedTools=["*"],
            )
        except (BotoCoreError, ClientError) as error:
            raise HarnessProvisionError(reason=str(error)) from error

        return HarnessState.model_validate(response["harness"])

    @override
    async def get_harness(self, bot: Bot) -> HarnessState:
        harness_id = _require_harness(bot=bot)

        try:
            response = await self.client.get_harness(harnessId=harness_id)
        except (BotoCoreError, ClientError) as error:
            raise HarnessProvisionError(reason=str(error)) from error

        return HarnessState.model_validate(response["harness"])

    @override
    async def delete_harness(self, bot: Bot) -> None:
        harness_id = _require_harness(bot=bot)

        try:
            await self.client.delete_harness(harnessId=harness_id)
        except ClientError as error:
            if error.response.get("Error", {}).get("Code") == MISSING_RESOURCE:
                return
            raise HarnessProvisionError(reason=str(error)) from error
        except BotoCoreError as error:
            raise HarnessProvisionError(reason=str(error)) from error

    def _require_role(self) -> str:
        if self.execution_role_arn is None:
            raise HarnessProvisionError(reason="TANUKI_HARNESS_ROLE_ARN is not set")

        return self.execution_role_arn


def _require_harness(bot: Bot) -> str:
    if bot.harness_id is None:
        raise HarnessProvisionError(reason=f"bot {bot.name!r} has no harness")

    return bot.harness_id


def _build_tools(bot: Bot) -> list[HarnessToolTypeDef]:
    tools: list[HarnessToolTypeDef] = [
        {
            "type": "inline_function",
            "name": function.name,
            "config": {
                "inlineFunction": {
                    "description": function.description,
                    "inputSchema": function.input_schema,
                },
            },
        }
        for function in describe_tools(bot=bot)
    ]

    if BotTool.BROWSER.value in bot.tools:
        tools.append({"type": "agentcore_browser", "name": "browser"})

    if BotTool.CODE_INTERPRETER.value in bot.tools:
        tools.append({"type": "agentcore_code_interpreter", "name": "code_interpreter"})

    return tools
