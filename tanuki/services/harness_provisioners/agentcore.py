from typing import TYPE_CHECKING, override

from botocore.exceptions import BotoCoreError, ClientError
from pydantic import JsonValue

from tanuki.errors.harness import HarnessBusyError, HarnessProvisionError
from tanuki.lib.models import MODEL_CHOICES
from tanuki.models.bot import Bot
from tanuki.proto.harness import HarnessProvisionProtocol
from tanuki.schema.harness import HarnessState

if TYPE_CHECKING:
    from types_aiobotocore_bedrock_agentcore_control import BedrockAgentCoreControlClient
    from types_aiobotocore_bedrock_agentcore_control.type_defs import (
        HarnessMemoryConfigurationTypeDef,
        HarnessModelConfigurationTypeDef,
        HarnessSystemContentBlockTypeDef,
    )
    from types_aiobotocore_logs import CloudWatchLogsClient

HARNESS_PREFIX = "tanuki_"
MISSING_RESOURCE = "ResourceNotFoundException"
BUSY_RESOURCE = "ConflictException"
RUNTIME_LOG_GROUP = "/aws/bedrock-agentcore/runtimes/{runtime_id}-DEFAULT"
MEMORY: HarnessMemoryConfigurationTypeDef = {
    "managedMemoryConfiguration": {"strategies": ["SEMANTIC", "SUMMARIZATION", "USER_PREFERENCE"]}
}
HARNESS_PROMPT = "Tanuki sends this bot's instructions, tools and skills with every message."
SYSTEM_PROMPT: list[HarnessSystemContentBlockTypeDef] = [{"text": HARNESS_PROMPT}]


class AgentCoreHarnessProvisioner(HarnessProvisionProtocol):
    def __init__(
        self,
        client: BedrockAgentCoreControlClient,
        logs: CloudWatchLogsClient | None,
        execution_role_arn: str | None,
        default_model_id: str,
        default_model_request_fields: dict[str, JsonValue] | None,
    ) -> None:
        self.client = client
        self.logs = logs
        self.execution_role_arn = execution_role_arn
        self.default_model_id = default_model_id
        self.default_model_request_fields = default_model_request_fields

    @override
    async def create_harness(self, bot: Bot) -> HarnessState:
        execution_role_arn = self._require_role()

        try:
            response = await self.client.create_harness(
                harnessName=f"{HARNESS_PREFIX}{bot.id.hex}",
                executionRoleArn=execution_role_arn,
                model=self._model_config(bot=bot),
                systemPrompt=SYSTEM_PROMPT,
                tools=[],
                skills=[],
                allowedTools=[],
                memory=MEMORY,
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
                model=self._model_config(bot=bot),
                systemPrompt=SYSTEM_PROMPT,
                tools=[],
                skills=[],
                allowedTools=[],
                memory={"optionalValue": MEMORY},
            )
        except ClientError as error:
            if error.response.get("Error", {}).get("Code") == BUSY_RESOURCE:
                raise HarnessBusyError(reason=str(error)) from error
            raise HarnessProvisionError(reason=str(error)) from error
        except BotoCoreError as error:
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
    async def needs_update(self, bot: Bot) -> bool:
        harness_id = _require_harness(bot=bot)

        try:
            response = await self.client.get_harness(harnessId=harness_id)
        except (BotoCoreError, ClientError) as error:
            raise HarnessProvisionError(reason=str(error)) from error

        harness = response["harness"]
        wanted = self._model_config(bot=bot).get("bedrockModelConfig", {})
        actual = harness.get("model", {}).get("bedrockModelConfig", {})
        prompt = [block.get("text") for block in harness.get("systemPrompt", [])]
        leftovers = [harness.get("tools", []), harness.get("skills", []), harness.get("allowedTools", [])]
        model_drifted = actual.get("modelId") != wanted.get("modelId") or actual.get(
            "additionalParams"
        ) != wanted.get("additionalParams")

        return any([model_drifted, prompt != [HARNESS_PROMPT], *(len(items) > 0 for items in leftovers)])

    @override
    async def delete_harness(self, harness_id: str) -> None:
        try:
            response = await self.client.get_harness(harnessId=harness_id)
            await self.client.delete_harness(harnessId=harness_id)
        except ClientError as error:
            if _missing(error=error):
                return
            raise HarnessProvisionError(reason=str(error)) from error
        except BotoCoreError as error:
            raise HarnessProvisionError(reason=str(error)) from error

        environment = response["harness"].get("environment", {}).get("agentCoreRuntimeEnvironment", {})
        runtime_id = environment.get("agentRuntimeId")

        if runtime_id is not None:
            await self._delete_logs(runtime_id=runtime_id)

    async def _delete_logs(self, runtime_id: str) -> None:
        if self.logs is None:
            return

        try:
            await self.logs.delete_log_group(logGroupName=RUNTIME_LOG_GROUP.format(runtime_id=runtime_id))
        except ClientError as error:
            if not _missing(error=error):
                raise HarnessProvisionError(reason=str(error)) from error
        except BotoCoreError as error:
            raise HarnessProvisionError(reason=str(error)) from error

    def _model_config(self, bot: Bot) -> HarnessModelConfigurationTypeDef:
        choice = MODEL_CHOICES.get(bot.model_id)
        fields = (
            choice.request_fields(thinking=bot.config.thinking)
            if choice is not None
            else self.default_model_request_fields
            if bot.model_id == self.default_model_id
            else None
        )

        if fields is None:
            return {"bedrockModelConfig": {"modelId": bot.model_id}}

        additional = {"additionalModelRequestFields": fields}
        return {"bedrockModelConfig": {"modelId": bot.model_id, "additionalParams": additional}}

    def _require_role(self) -> str:
        if self.execution_role_arn is None:
            raise HarnessProvisionError(reason="TANUKI_HARNESS_ROLE_ARN is not set")

        return self.execution_role_arn


def _missing(error: ClientError) -> bool:
    return error.response.get("Error", {}).get("Code") == MISSING_RESOURCE


def _require_harness(bot: Bot) -> str:
    if bot.harness_id is None:
        raise HarnessProvisionError(reason=f"bot {bot.name!r} has no harness")

    return bot.harness_id
