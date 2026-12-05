from typing import TYPE_CHECKING, override

from botocore.exceptions import BotoCoreError, ClientError
from pydantic import JsonValue, ValidationError

from tanuki.errors.dream import DreamSynthesisError
from tanuki.lib.builtins import DREAM_FUNCTION
from tanuki.lib.prompts import DREAM_INPUT_TEMPLATE, DREAM_SYSTEM_PROMPT, render
from tanuki.models.bot import Bot
from tanuki.proto.instruction import DreamSynthesisProtocol
from tanuki.schema.instruction import DreamDetail, ScoredInstruction

if TYPE_CHECKING:
    from types_aiobotocore_bedrock_runtime import BedrockRuntimeClient


class DreamModelService(DreamSynthesisProtocol):
    def __init__(
        self,
        client: BedrockRuntimeClient,
        model_id: str,
        model_request_fields: dict[str, JsonValue] | None,
    ) -> None:
        self.client = client
        self.model_id = model_id
        self.model_request_fields = model_request_fields

    @override
    async def synthesize(
        self,
        bot: Bot,
        standing: str | None,
        instructions: list[ScoredInstruction],
    ) -> DreamDetail:
        description = render(
            template=DREAM_INPUT_TEMPLATE,
            bot=bot,
            standing=standing,
            instructions=instructions,
        )

        try:
            response = await self.client.converse(
                modelId=self.model_id,
                system=[{"text": DREAM_SYSTEM_PROMPT}],
                messages=[
                    {
                        "role": "user",
                        "content": [{"text": description}],
                    },
                ],
                toolConfig={
                    "tools": [
                        {
                            "toolSpec": {
                                "name": DREAM_FUNCTION.name,
                                "description": DREAM_FUNCTION.description,
                                "inputSchema": {"json": DREAM_FUNCTION.input_schema},
                            },
                        },
                    ],
                    "toolChoice": {"tool": {"name": DREAM_FUNCTION.name}},
                },
                additionalModelRequestFields=self.model_request_fields or {},
            )
        except (BotoCoreError, ClientError) as error:
            raise DreamSynthesisError(reason=str(error)) from error

        message = response["output"].get("message")

        if message is None:
            raise DreamSynthesisError(reason="the model returned no message")

        for block in message["content"]:
            tool_use = block.get("toolUse")

            if tool_use is None or tool_use["name"] != DREAM_FUNCTION.name:
                continue

            try:
                return DreamDetail.model_validate(tool_use["input"])
            except ValidationError as error:
                raise DreamSynthesisError(reason=str(error)) from error

        raise DreamSynthesisError(reason="the model didn't call record_dream")
