from dataclasses import dataclass
from enum import StrEnum

from pydantic import JsonValue

from tanuki.schema.bot import BotModelName, BotThinking

EFFORTS = {BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"}


class ReasoningStyle(StrEnum):
    OUTPUT_CONFIG = "output_config"
    REASONING = "reasoning"


@dataclass(frozen=True)
class ModelChoice:
    model_id: str
    name: BotModelName
    summary: str
    reasoning: ReasoningStyle

    def request_fields(self, thinking: BotThinking) -> dict[str, JsonValue]:
        effort = {"effort": EFFORTS[thinking]}

        match self.reasoning:
            case ReasoningStyle.OUTPUT_CONFIG:
                return {"output_config": effort}
            case ReasoningStyle.REASONING:
                return {"reasoning": effort}


MODELS = (
    ModelChoice(
        model_id="global.anthropic.claude-opus-5-5",
        name=BotModelName.CLAUDE_OPUS,
        summary="Anthropic's most capable model here. Best for hard problems and careful writing; "
        "the slowest and priciest option.",
        reasoning=ReasoningStyle.OUTPUT_CONFIG,
    ),
    ModelChoice(
        model_id="global.anthropic.claude-sonnet-5-5",
        name=BotModelName.CLAUDE_SONNET,
        summary="A strong all-rounder: quick, good with tools, and about half the price of Opus.",
        reasoning=ReasoningStyle.OUTPUT_CONFIG,
    ),
    ModelChoice(
        model_id="global.anthropic.claude-haiku-5-5",
        name=BotModelName.CLAUDE_HAIKU,
        summary="The fastest and cheapest Claude. Fits simple, chatty or high-volume bots.",
        reasoning=ReasoningStyle.OUTPUT_CONFIG,
    ),
    ModelChoice(
        model_id="global.amazon.ergo-1.0",
        name=BotModelName.AMAZON_ERGO,
        summary="Amazon's own general-purpose model.",
        reasoning=ReasoningStyle.REASONING,
    ),
    ModelChoice(
        model_id="global.openai.gpt-6.1-sol",
        name=BotModelName.GPT_SOL,
        summary="OpenAI's general-purpose model, for people who prefer GPT.",
        reasoning=ReasoningStyle.REASONING,
    ),
)

MODEL_CHOICES = {choice.model_id: choice for choice in MODELS}
MODEL_NAMES = {choice.name: choice for choice in MODELS}
