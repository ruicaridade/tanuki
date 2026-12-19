from pydantic_ai.models.bedrock import BedrockConverseModel, BedrockModelSettings
from pydantic_ai.providers.bedrock import BedrockProvider
from pydantic_ai.settings import ModelSettings


class BedrockModels:
    def __init__(
        self,
        *,
        provider: BedrockProvider,
        settings: dict[tuple[str, str], BedrockModelSettings] | None = None,
    ) -> None:
        self.provider = provider
        self.settings = settings or {}

    def select(self, model: str, thinking: str) -> tuple[BedrockConverseModel, ModelSettings]:
        return BedrockConverseModel(model_name=model, provider=self.provider), self.settings.get(
            (model, thinking), BedrockModelSettings()
        )
