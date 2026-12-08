from typing import override

from pydantic import JsonValue
from pydantic_ai.models.bedrock import BedrockConverseModel, BedrockModelSettings
from pydantic_ai.providers.bedrock import BedrockProvider

from tanuki.lib.models import MODEL_CHOICES, BotModel
from tanuki.models.bot import Bot
from tanuki.proto.agent import ModelCatalogProtocol


class BedrockModelCatalog(ModelCatalogProtocol):
    def __init__(
        self,
        provider: BedrockProvider,
        default_model_id: str,
        default_request_fields: dict[str, JsonValue] | None,
    ) -> None:
        self.provider = provider
        self.default_model_id = default_model_id
        self.default_request_fields = default_request_fields

    @override
    def model(self, bot: Bot) -> BotModel:
        choice = MODEL_CHOICES.get(bot.model_id)
        fields = (
            choice.request_fields(thinking=bot.config.thinking)
            if choice is not None
            else self.default_request_fields
            if bot.model_id == self.default_model_id
            else None
        )
        settings = BedrockModelSettings()

        if fields is not None:
            settings["bedrock_additional_model_requests_fields"] = fields

        return BotModel(
            model=BedrockConverseModel(model_name=bot.model_id, provider=self.provider),
            settings=settings,
        )
