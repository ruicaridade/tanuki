from dataclasses import dataclass

from pydantic_ai.models import Model
from pydantic_ai.settings import ModelSettings


@dataclass(frozen=True)
class BotModel:
    model: Model
    settings: ModelSettings
