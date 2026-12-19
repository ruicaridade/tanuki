from dataclasses import dataclass, field

from tanuki.schema.bot import BotModelAlternative


@dataclass(frozen=True)
class ModelChoice:
    model_id: str
    name: str
    summary: str
    best_for: str
    alternatives: tuple[BotModelAlternative, ...]
    deprecated: bool = field(default=False, kw_only=True)
