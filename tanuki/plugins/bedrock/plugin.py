from collections.abc import AsyncGenerator, Sequence
from contextlib import asynccontextmanager
from typing import ClassVar, override

from pydantic_ai.models.bedrock import BedrockConverseModel, BedrockModelSettings
from pydantic_ai.providers.bedrock import BedrockProvider

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.models import BotModel, ModelChoice
from tanuki.lib.plugin import ModelPlugin
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.bedrock.choices import CHOICES, MODELS
from tanuki.plugins.bedrock.settings import BedrockSettings
from tanuki.schema.bot import BotThinking


class BedrockPlugin(ModelPlugin):
    name: ClassVar[str] = "bedrock"
    provider: BedrockProvider | None = None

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
        return MODELS

    @override
    def model(self, model_id: str, thinking: BotThinking) -> BotModel:
        if self.provider is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return BotModel(
            model=BedrockConverseModel(model_name=model_id, provider=self.provider),
            settings=BedrockModelSettings(
                bedrock_additional_model_requests_fields=CHOICES[model_id].request_fields(thinking=thinking)
            ),
        )
