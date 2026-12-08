from dataclasses import dataclass, field
from enum import StrEnum

from pydantic import JsonValue
from pydantic_ai.models import Model
from pydantic_ai.settings import ModelSettings

from tanuki.schema.bot import BotModelAlternative, BotModelName, BotThinking

DEFAULT_EFFORTS = {BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"}


@dataclass(frozen=True)
class BotModel:
    model: Model
    settings: ModelSettings


class ReasoningStyle(StrEnum):
    OUTPUT_CONFIG = "output_config"
    REASONING = "reasoning"
    REASONING_EFFORT = "reasoning_effort"


@dataclass(frozen=True)
class ModelChoice:
    model_id: str
    name: BotModelName
    reasoning: ReasoningStyle
    summary: str
    best_for: str
    alternatives: tuple[BotModelAlternative, ...]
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


MODELS = (
    ModelChoice(
        model_id="global.anthropic.claude-opus-5-5",
        name=BotModelName.CLAUDE_OPUS,
        reasoning=ReasoningStyle.OUTPUT_CONFIG,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=(
            "Anthropic's flagship and the strongest all-rounder here, best at long multi-step "
            "work, hard coding and careful writing. Costs twice Sonnet and is the slowest "
            "Claude."
        ),
        best_for=(
            "Bots that run long agentic tasks, write or review code, or draft text people will publish."
        ),
        alternatives=(
            BotModelAlternative(
                name=BotModelName.GPT_ASTRA,
                difference=(
                    "Similar top tier and stronger on professional documents, spreadsheets "
                    "and science, but about twice the price."
                ),
            ),
            BotModelAlternative(
                name=BotModelName.KIMI,
                difference=(
                    "Close on agentic coding at the same price, with open weights and a "
                    "1M-token context, but less proven."
                ),
            ),
        ),
    ),
    ModelChoice(
        model_id="global.anthropic.claude-sonnet-5-5",
        name=BotModelName.CLAUDE_SONNET,
        reasoning=ReasoningStyle.OUTPUT_CONFIG,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=("Nearly Opus-level quality at half the price and about 1.5 times faster. Good with tools."),
        best_for="Most bots: assistants, research, planning, coding help and everyday writing.",
        alternatives=(
            BotModelAlternative(
                name=BotModelName.GPT_SOL,
                difference=("Same price and comparable quality; pick it when people prefer how GPT writes."),
            ),
            BotModelAlternative(
                name=BotModelName.GLM,
                difference=(
                    "Cheaper, with open weights and a 1M-token context, but text only and "
                    "slower because it always reasons."
                ),
            ),
        ),
    ),
    ModelChoice(
        model_id="global.anthropic.claude-haiku-5-5",
        name=BotModelName.CLAUDE_HAIKU,
        reasoning=ReasoningStyle.OUTPUT_CONFIG,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=(
            "The fastest and cheapest Claude, a fraction of the cost of Sonnet. Weaker on hard reasoning."
        ),
        best_for="High-volume or chatty bots: quick answers, triage, summaries and routing.",
        alternatives=(
            BotModelAlternative(
                name=BotModelName.AMAZON_ERGO,
                difference=(
                    "Also cheap and better at tool-heavy and coding work, but text only and slower to answer."
                ),
            ),
        ),
    ),
    ModelChoice(
        model_id="global.amazon.ergo-1.0",
        name=BotModelName.AMAZON_ERGO,
        reasoning=ReasoningStyle.REASONING,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=(
            "Amazon's open-weights model for agentic coding and professional work. Cheap and "
            "fast with a 1M-token context, but text only and with few independent benchmarks."
        ),
        best_for="Cost-sensitive bots that use tools or write code.",
        alternatives=(
            BotModelAlternative(
                name=BotModelName.CLAUDE_HAIKU,
                difference=("Faster for short replies and reads images, but weaker at multi-step tool work."),
            ),
            BotModelAlternative(
                name=BotModelName.GLM,
                difference=("Stronger at coding for a little more, but slower because it always reasons."),
            ),
        ),
    ),
    ModelChoice(
        model_id="global.openai.gpt-6.2-astra",
        name=BotModelName.GPT_ASTRA,
        reasoning=ReasoningStyle.REASONING,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=(
            "OpenAI's flagship for hard professional work: documents, financial models, legal "
            "drafting and science. The most expensive model here."
        ),
        best_for=("Bots that produce professional deliverables or do scientific and technical analysis."),
        alternatives=(
            BotModelAlternative(
                name=BotModelName.CLAUDE_OPUS,
                difference="Stronger at coding and long agentic work and about half the price.",
            ),
            BotModelAlternative(
                name=BotModelName.GPT_SOL,
                difference=(
                    "Matches it on coding at a quarter of the price; escalate to Astra only "
                    "for professional and science work."
                ),
            ),
        ),
    ),
    ModelChoice(
        model_id="global.openai.gpt-6.2-sol",
        name=BotModelName.GPT_SOL,
        reasoning=ReasoningStyle.REASONING,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=("OpenAI's everyday model, within a point of Astra on coding at a quarter of the price."),
        best_for="Coding, writing and agent loops, especially for people who prefer GPT.",
        alternatives=(
            BotModelAlternative(
                name=BotModelName.CLAUDE_SONNET,
                difference="Same price and quality band, with an Anthropic writing style.",
            ),
        ),
    ),
    ModelChoice(
        model_id="global.xai.grok-4.7",
        name=BotModelName.GROK,
        reasoning=ReasoningStyle.REASONING,
        efforts={BotThinking.FAST: "low", BotThinking.DEEP: "xhigh"},
        summary=(
            "xAI's newest model, aimed at coding and agents. Cheap per token but uses many of them, "
            "takes 20 to 80 seconds even for simple replies, and independent benchmarks place it mid-pack."
        ),
        best_for="Experiments, or coding bots where people specifically want Grok.",
        alternatives=(
            BotModelAlternative(
                name=BotModelName.CLAUDE_SONNET,
                difference="More reliable for a similar total cost once token use is counted.",
            ),
            BotModelAlternative(
                name=BotModelName.GPT_SOL,
                difference="Stronger on coding benchmarks at a similar total cost.",
            ),
        ),
    ),
    ModelChoice(
        model_id="global.zai.glm-5.4",
        name=BotModelName.GLM,
        reasoning=ReasoningStyle.REASONING_EFFORT,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=(
            "Z.AI's newest model, rated the best open-weight coder in early reviews. Cheap "
            "with a 1M-token context, but text only, always reasons and can overthink."
        ),
        best_for="Long, multi-file coding work on a budget.",
        alternatives=(
            BotModelAlternative(
                name=BotModelName.KIMI,
                difference=(
                    "Reads images and is stronger on agentic benchmarks, but about three times the price."
                ),
            ),
            BotModelAlternative(
                name=BotModelName.CLAUDE_SONNET,
                difference="Faster and more predictable for a bit more money.",
            ),
        ),
    ),
    ModelChoice(
        model_id="global.moonshotai.kimi-k3.1",
        name=BotModelName.KIMI,
        reasoning=ReasoningStyle.REASONING_EFFORT,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=(
            "Moonshot's most capable open-weight model, close to Opus 5.5 on agentic coding. "
            "Reads images and holds a 1M-token context, but costs as much as Opus here."
        ),
        best_for="Long coding and knowledge work over large repositories, documents and images.",
        alternatives=(
            BotModelAlternative(
                name=BotModelName.CLAUDE_OPUS,
                difference="Slightly stronger at the same price.",
            ),
            BotModelAlternative(
                name=BotModelName.GLM,
                difference="About a third of the price, but text only.",
            ),
        ),
    ),
)

MODEL_CHOICES = {choice.model_id: choice for choice in MODELS}
MODEL_NAMES = {choice.name: choice for choice in MODELS}
