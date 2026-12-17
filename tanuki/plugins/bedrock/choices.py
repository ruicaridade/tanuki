from dataclasses import dataclass, field
from datetime import timedelta
from enum import StrEnum

from pydantic import JsonValue
from pydantic_ai.providers.bedrock import BedrockModelProfile

from tanuki.lib.models import ModelChoice
from tanuki.schema.bot import BotThinking

DEFAULT_EFFORTS = {BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"}
ASTRA_6_3_PROFILE = BedrockModelProfile(
    bedrock_supported_on_converse=True,
    bedrock_supports_tool_choice=True,
    bedrock_disallows_sampling_settings=True,
    bedrock_supports_stop_sequences=False,
    bedrock_thinking_variant="openai_responses",
    supports_thinking=True,
    thinking_always_enabled=True,
    context_window=1_050_000,
    default_cache_retention=timedelta(minutes=30),
)


class ReasoningStyle(StrEnum):
    OUTPUT_CONFIG = "output_config"
    REASONING = "reasoning"
    REASONING_EFFORT = "reasoning_effort"


@dataclass(frozen=True)
class BedrockChoice(ModelChoice):
    reasoning: ReasoningStyle
    efforts: dict[BotThinking, str] = field(default_factory=lambda: dict(DEFAULT_EFFORTS))
    profile: BedrockModelProfile | None = None

    def request_fields(self, thinking: BotThinking) -> dict[str, JsonValue]:
        effort = self.efforts[thinking]

        match self.reasoning:
            case ReasoningStyle.OUTPUT_CONFIG:
                fields: dict[str, JsonValue] = {"output_config": {"effort": effort}}
                if self.model_id.endswith(("anthropic.claude-haiku-5-5", "anthropic.claude-opus-5-5")):
                    fields["anthropic_beta"] = ["thinking-binding-controls-2026-08-01"]
                    fields["thinking"] = {
                        "type": "adaptive",
                        "block_binding": {"prefix_mismatch_behavior": "drop_block"},
                    }
                return fields
            case ReasoningStyle.REASONING:
                return {"reasoning": {"effort": effort}}
            case ReasoningStyle.REASONING_EFFORT:
                return {"reasoning_effort": effort}
