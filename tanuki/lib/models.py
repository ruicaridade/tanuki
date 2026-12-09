from dataclasses import dataclass

from pydantic_ai.models import Model
from pydantic_ai.settings import ModelSettings

from tanuki.schema.bot import BotModelAlternative


@dataclass(frozen=True)
class BotModel:
    model: Model
    settings: ModelSettings


@dataclass(frozen=True)
class ModelChoice:
    model_id: str
    name: str
    summary: str
    best_for: str
    alternatives: tuple[BotModelAlternative, ...]
