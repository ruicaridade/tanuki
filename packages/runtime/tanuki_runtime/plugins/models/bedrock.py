from collections.abc import Sequence

from pydantic_ai.models.bedrock import BedrockConverseModel, BedrockModelSettings
from pydantic_ai.providers.bedrock import BedrockProvider
from pydantic_ai.settings import ModelSettings

from tanuki_protocol.runtime import BotThinking
from tanuki_runtime.plugins.models.choices import BedrockChoice


class BedrockModels:
    def __init__(
        self,
        *,
        provider: BedrockProvider,
        choices: Sequence[BedrockChoice] = (),
    ) -> None:
        self.provider = provider
        self.choices = {choice.model_id: choice for choice in choices}

    def select(self, model: str, thinking: BotThinking) -> tuple[BedrockConverseModel, ModelSettings]:
        choice = self.choices.get(model)
        settings = BedrockModelSettings()
        if model.endswith("amazon.nova-micro-v1:0"):
            settings["bedrock_cache_messages"] = False
            settings["bedrock_cache_instructions"] = True

        if choice is not None:
            settings["bedrock_additional_model_requests_fields"] = choice.request_fields(thinking=thinking)

        return BedrockConverseModel(
            model_name=model, provider=self.provider, profile=choice.profile if choice else None
        ), settings
