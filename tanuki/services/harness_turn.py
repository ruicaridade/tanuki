from collections.abc import AsyncIterator
from typing import TYPE_CHECKING, override

from botocore.exceptions import BotoCoreError, ClientError

from tanuki.errors.bot import BotNotReadyError
from tanuki.errors.harness import HarnessInvokeError
from tanuki.models.bot import Bot
from tanuki.proto.harness import HarnessTurnProtocol
from tanuki.schema.bot import BotChannel
from tanuki.schema.harness import HarnessStreamEvent, HarnessToolResult
from tanuki.tools.toolbox import allowed_tools, harness_tools

if TYPE_CHECKING:
    from types_aiobotocore_bedrock_agentcore import BedrockAgentCoreClient
    from types_aiobotocore_bedrock_agentcore.type_defs import HarnessContentBlockTypeDef


class HarnessTurnService(HarnessTurnProtocol):
    def __init__(self, client: BedrockAgentCoreClient) -> None:
        self.client = client

    @override
    def send_text(
        self,
        *,
        bot: Bot,
        session_id: str,
        actor_id: str,
        system_prompt: str,
        channel: BotChannel,
        text: str,
    ) -> AsyncIterator[HarnessStreamEvent]:
        return self._invoke(
            bot=bot,
            session_id=session_id,
            actor_id=actor_id,
            system_prompt=system_prompt,
            channel=channel,
            content=[{"text": text}],
        )

    @override
    def send_tool_results(
        self,
        *,
        bot: Bot,
        session_id: str,
        actor_id: str,
        system_prompt: str,
        channel: BotChannel,
        results: list[HarnessToolResult],
    ) -> AsyncIterator[HarnessStreamEvent]:
        content: list[HarnessContentBlockTypeDef] = [
            {
                "toolResult": {
                    "toolUseId": result.tool_use_id,
                    "content": [{"text": result.text}],
                    "status": "error" if result.failed else "success",
                },
            }
            for result in results
        ]
        return self._invoke(
            bot=bot,
            session_id=session_id,
            actor_id=actor_id,
            system_prompt=system_prompt,
            channel=channel,
            content=content,
        )

    async def _invoke(
        self,
        *,
        bot: Bot,
        session_id: str,
        actor_id: str,
        system_prompt: str,
        channel: BotChannel,
        content: list[HarnessContentBlockTypeDef],
    ) -> AsyncIterator[HarnessStreamEvent]:
        if bot.harness_arn is None:
            raise BotNotReadyError(name=bot.name, status=bot.status)

        tools = harness_tools(bot=bot, channel=channel)

        try:
            response = await self.client.invoke_harness(
                harnessArn=bot.harness_arn,
                runtimeSessionId=session_id,
                actorId=actor_id,
                systemPrompt=[{"text": system_prompt}],
                tools=tools,
                allowedTools=allowed_tools(bot=bot, tools=tools),
                messages=[{"role": "user", "content": content}],
            )

            async for event in response["stream"]:
                yield HarnessStreamEvent.model_validate(event)
        except (BotoCoreError, ClientError) as error:
            raise HarnessInvokeError(reason=str(error)) from error
