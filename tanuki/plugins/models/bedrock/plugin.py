from collections.abc import AsyncGenerator, Sequence
from contextlib import asynccontextmanager
from typing import ClassVar, override

from pydantic_ai.models.bedrock import BedrockConverseModel, BedrockModelSettings
from pydantic_ai.providers.bedrock import BedrockProvider

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.models import ModelChoice
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.harnesses.pydantic_ai.model import BotModel
from tanuki.plugins.harnesses.pydantic_ai.plugin import PydanticAIModelPlugin
from tanuki.plugins.models.bedrock.choices import BedrockChoice
from tanuki.plugins.models.bedrock.settings import BedrockSettings
from tanuki.schema.bot import BotThinking


class BedrockPlugin(PydanticAIModelPlugin):
    name: ClassVar[str] = "bedrock"
    provider: BedrockProvider | None = None

    def __init__(self, models: Sequence[BedrockChoice]) -> None:
        self.offered = tuple(models)
        self.choices = {choice.model_id: choice for choice in models}

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        settings = BedrockSettings()
        self.provider = BedrockProvider(aws_read_timeout=settings.read_timeout)

        try:
            yield
        finally:
            self.provider = None

    @override
    def models(self) -> Sequence[ModelChoice]:
        return self.offered

    @override
    def model(self, model_id: str, thinking: BotThinking) -> BotModel:
        if self.provider is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        choice = self.choices[model_id]
        return BotModel(
            model=BedrockConverseModel(model_name=model_id, provider=self.provider, profile=choice.profile),
            settings=BedrockModelSettings(
                bedrock_additional_model_requests_fields=choice.request_fields(thinking=thinking)
            ),
        )
