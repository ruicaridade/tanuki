from dataclasses import dataclass, field
from enum import StrEnum

from pydantic import JsonValue

from tanuki.lib.models import ModelChoice
from tanuki.schema.bot import BotThinking

DEFAULT_EFFORTS = {BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"}


class ReasoningStyle(StrEnum):
    OUTPUT_CONFIG = "output_config"
    REASONING = "reasoning"
    REASONING_EFFORT = "reasoning_effort"


@dataclass(frozen=True)
class BedrockChoice(ModelChoice):
    reasoning: ReasoningStyle
    efforts: dict[BotThinking, str] = field(default_factory=lambda: dict(DEFAULT_EFFORTS))

    def request_fields(self, thinking: BotThinking) -> dict[str, JsonValue]:
        effort = self.efforts[thinking]

        match self.reasoning:
            case ReasoningStyle.OUTPUT_CONFIG:
                return {"output_config": {"effort": effort}}
            case ReasoningStyle.REASONING:
                return {"reasoning": {"effort": effort}}
            case ReasoningStyle.REASONING_EFFORT:
                return {"reasoning_effort": effort}
