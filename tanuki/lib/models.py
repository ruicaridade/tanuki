from dataclasses import dataclass, field
from decimal import Decimal

from pydantic_ai.models import Model
from pydantic_ai.settings import ModelSettings

from tanuki.schema.bot import BotModelAlternative


@dataclass(frozen=True)
class ModelPrice:
    input: Decimal
    output: Decimal
    cache_read: Decimal
    cache_write: Decimal
    long_context: LongContextPrice | None = None


@dataclass(frozen=True)
class LongContextPrice:
    above_input_tokens: int
    price: ModelPrice


@dataclass(frozen=True)
class BotModel:
    model: Model
    settings: ModelSettings
    price: ModelPrice | None = None


@dataclass(frozen=True)
class ModelChoice:
    model_id: str
    name: str
    summary: str
    best_for: str
    alternatives: tuple[BotModelAlternative, ...]
    price: ModelPrice | None = field(default=None, kw_only=True)
    deprecated: bool = field(default=False, kw_only=True)
