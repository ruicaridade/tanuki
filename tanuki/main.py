from decimal import Decimal
from enum import StrEnum

from fastapi import APIRouter

from tanuki.app import Tanuki
from tanuki.lib.models import LongContextPrice, ModelPrice
from tanuki.plugins.archive.plugin import S3ArchivePlugin
from tanuki.plugins.bedrock.choices import ASTRA_6_3_PROFILE, BedrockChoice, ReasoningStyle
from tanuki.plugins.bedrock.plugin import BedrockPlugin
from tanuki.plugins.browser.plugin import BrowserPlugin
from tanuki.plugins.cloudflare_access.plugin import CloudflareAccessPlugin
from tanuki.plugins.cloudflare_access.schema import AccessSettings
from tanuki.plugins.code_interpreter.plugin import CodeInterpreterPlugin
from tanuki.plugins.dashboard.plugin import DashboardPlugin
from tanuki.plugins.datadog.plugin import DatadogPlugin
from tanuki.plugins.github.plugin import GithubPlugin
from tanuki.plugins.google_drive.plugin import GoogleDrivePlugin
from tanuki.plugins.google_drive.router import router as drive_management
from tanuki.plugins.linear.plugin import LinearPlugin
from tanuki.plugins.memory.plugin import MemoryPlugin
from tanuki.plugins.oidc.plugin import OidcPlugin
from tanuki.plugins.schedules.plugin import SchedulesPlugin
from tanuki.plugins.sentry.plugin import SentryPlugin
from tanuki.plugins.skill_packages.plugin import SkillPackagesPlugin
from tanuki.plugins.skill_packages.plugin import router as skill_management
from tanuki.plugins.slack.plugin import SlackPlugin, get_slack
from tanuki.plugins.slack.router import management_router as slack_management
from tanuki.schema.bot import BotModelAlternative, BotThinking


class BedrockModelName(StrEnum):
    CLAUDE_OPUS = "Claude Opus 5.5"
    CLAUDE_SONNET = "Claude Sonnet 5.5"
    CLAUDE_HAIKU = "Claude Haiku 5.5"
    AMAZON_ERGO = "Amazon Ergo"
    GPT_ASTRA = "GPT-6.3 Astra"
    GPT_ASTRA_6_2 = "GPT-6.2 Astra"
    GPT_SOL = "GPT-6.2 Sol"
    GROK = "Grok 4.7"
    GLM = "GLM 5.4"
    KIMI = "Kimi K3.1"


MODELS = (
    BedrockChoice(
        model_id="global.anthropic.claude-sonnet-5-5",
        name=BedrockModelName.CLAUDE_SONNET,
        reasoning=ReasoningStyle.OUTPUT_CONFIG,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=("Nearly Opus-level quality at half the price and about 1.5 times faster. Good with tools."),
        best_for="Most bots: assistants, research, planning, coding help and everyday writing.",
        alternatives=(
            BotModelAlternative(
                name=BedrockModelName.GPT_SOL,
                difference=("Same price and comparable quality; pick it when people prefer how GPT writes."),
            ),
            BotModelAlternative(
                name=BedrockModelName.GLM,
                difference=(
                    "Cheaper, with open weights and a 1M-token context, but text only and "
                    "slower because it always reasons."
                ),
            ),
        ),
    ),
    BedrockChoice(
        model_id="global.anthropic.claude-opus-5-5",
        name=BedrockModelName.CLAUDE_OPUS,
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
                name=BedrockModelName.GPT_ASTRA,
                difference="An OpenAI option for document review, spreadsheets and technical analysis.",
            ),
            BotModelAlternative(
                name=BedrockModelName.KIMI,
                difference=(
                    "Close on agentic coding at the same price, with open weights and a "
                    "1M-token context, but less proven."
                ),
            ),
        ),
    ),
    BedrockChoice(
        model_id="global.anthropic.claude-haiku-5-5",
        name=BedrockModelName.CLAUDE_HAIKU,
        reasoning=ReasoningStyle.OUTPUT_CONFIG,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=(
            "The fastest and cheapest Claude, a fraction of the cost of Sonnet. Weaker on hard reasoning."
        ),
        best_for="High-volume or chatty bots: quick answers, triage, summaries and routing.",
        alternatives=(
            BotModelAlternative(
                name=BedrockModelName.AMAZON_ERGO,
                difference=(
                    "Also cheap and better at tool-heavy and coding work, but text only and slower to answer."
                ),
            ),
        ),
    ),
    BedrockChoice(
        model_id="global.amazon.ergo-1.0",
        name=BedrockModelName.AMAZON_ERGO,
        reasoning=ReasoningStyle.REASONING,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=(
            "Amazon's open-weights model for agentic coding and professional work. Cheap and "
            "fast with a 1M-token context, but text only and with few independent benchmarks."
        ),
        best_for="Cost-sensitive bots that use tools or write code.",
        alternatives=(
            BotModelAlternative(
                name=BedrockModelName.CLAUDE_HAIKU,
                difference=("Faster for short replies and reads images, but weaker at multi-step tool work."),
            ),
            BotModelAlternative(
                name=BedrockModelName.GLM,
                difference=("Stronger at coding for a little more, but slower because it always reasons."),
            ),
        ),
    ),
    BedrockChoice(
        model_id="global.openai.gpt-6.3-astra",
        name=BedrockModelName.GPT_ASTRA,
        reasoning=ReasoningStyle.REASONING,
        profile=ASTRA_6_3_PROFILE,
        price=ModelPrice(
            input=Decimal("8"),
            output=Decimal("40"),
            cache_read=Decimal("0.40"),
            cache_write=Decimal("10"),
            long_context=LongContextPrice(
                above_input_tokens=272_000,
                price=ModelPrice(
                    input=Decimal("16"),
                    output=Decimal("60"),
                    cache_read=Decimal("0.80"),
                    cache_write=Decimal("20"),
                ),
            ),
        ),
        summary=(
            "OpenAI's reasoning model for complex work across text and images, with a "
            "1.05 million token context window."
        ),
        best_for="Contract review, financial analysis, coding and tasks that combine many sources.",
        alternatives=(
            BotModelAlternative(
                name=BedrockModelName.CLAUDE_OPUS,
                difference="An Anthropic option for long coding tasks and careful writing.",
            ),
            BotModelAlternative(
                name=BedrockModelName.GPT_SOL,
                difference="A lower-cost OpenAI option for everyday writing and coding.",
            ),
        ),
    ),
    BedrockChoice(
        model_id="global.openai.gpt-6.2-astra",
        name=BedrockModelName.GPT_ASTRA_6_2,
        reasoning=ReasoningStyle.REASONING,
        deprecated=True,
        summary="Previous Astra release retained for existing bots.",
        best_for="Keeping existing workflows on their original model.",
        alternatives=(
            BotModelAlternative(name=BedrockModelName.GPT_ASTRA, difference="Current Astra release."),
        ),
    ),
    BedrockChoice(
        model_id="global.openai.gpt-6.2-sol",
        name=BedrockModelName.GPT_SOL,
        reasoning=ReasoningStyle.REASONING,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary="OpenAI's everyday model for writing, coding and working with tools.",
        best_for="Coding, writing and agent loops, especially for people who prefer GPT.",
        alternatives=(
            BotModelAlternative(
                name=BedrockModelName.CLAUDE_SONNET,
                difference="Same price and quality band, with an Anthropic writing style.",
            ),
        ),
    ),
    BedrockChoice(
        model_id="global.xai.grok-4.7",
        name=BedrockModelName.GROK,
        reasoning=ReasoningStyle.REASONING,
        efforts={BotThinking.FAST: "low", BotThinking.DEEP: "xhigh"},
        summary=(
            "xAI's newest model, aimed at coding and agents. Cheap per token but uses many of them, "
            "takes 20 to 80 seconds even for simple replies, and independent benchmarks place it mid-pack."
        ),
        best_for="Experiments, or coding bots where people specifically want Grok.",
        alternatives=(
            BotModelAlternative(
                name=BedrockModelName.CLAUDE_SONNET,
                difference="More reliable for a similar total cost once token use is counted.",
            ),
            BotModelAlternative(
                name=BedrockModelName.GPT_SOL,
                difference="Stronger on coding benchmarks at a similar total cost.",
            ),
        ),
    ),
    BedrockChoice(
        model_id="global.zai.glm-5.4",
        name=BedrockModelName.GLM,
        reasoning=ReasoningStyle.REASONING_EFFORT,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        price=ModelPrice(
            input=Decimal("1.40"),
            output=Decimal("4.40"),
            cache_read=Decimal("0.26"),
            cache_write=Decimal("1.75"),
        ),
        summary=(
            "Z.AI's newest model, rated the best open-weight coder in early reviews. Cheap "
            "with a 1M-token context, but text only, always reasons and can overthink."
        ),
        best_for="Long, multi-file coding work on a budget.",
        alternatives=(
            BotModelAlternative(
                name=BedrockModelName.KIMI,
                difference=(
                    "Reads images and is stronger on agentic benchmarks, but about three times the price."
                ),
            ),
            BotModelAlternative(
                name=BedrockModelName.CLAUDE_SONNET,
                difference="Faster and more predictable for a bit more money.",
            ),
        ),
    ),
    BedrockChoice(
        model_id="global.moonshotai.kimi-k3.1",
        name=BedrockModelName.KIMI,
        reasoning=ReasoningStyle.REASONING_EFFORT,
        efforts={BotThinking.FAST: "medium", BotThinking.DEEP: "xhigh"},
        summary=(
            "Moonshot's most capable open-weight model, close to Opus 5.5 on agentic coding. "
            "Reads images and holds a 1M-token context, but costs as much as Opus here."
        ),
        best_for="Long coding and knowledge work over large repositories, documents and images.",
        alternatives=(
            BotModelAlternative(
                name=BedrockModelName.CLAUDE_OPUS,
                difference="Slightly stronger at the same price.",
            ),
            BotModelAlternative(
                name=BedrockModelName.GLM,
                difference="About a third of the price, but text only.",
            ),
        ),
    ),
)


def build_tanuki() -> Tanuki:
    tanuki = Tanuki()
    if tanuki.settings.archive_bucket is not None:
        tanuki.register(plugin=S3ArchivePlugin(bucket=tanuki.settings.archive_bucket))

    if application := AccessSettings().cloudflare_access:
        tanuki.register(plugin=CloudflareAccessPlugin(application=application))

    tanuki.register(plugin=OidcPlugin())
    slack = APIRouter(prefix="/slack")
    slack.include_router(slack_management(services=get_slack))
    packages = APIRouter(prefix="/skill_packages")
    packages.include_router(skill_management)
    tanuki.register(plugin=DashboardPlugin(management=(slack, drive_management, packages)))
    tanuki.register(plugin=BedrockPlugin(models=MODELS))
    tanuki.register(plugin=CodeInterpreterPlugin(internet=True))
    tanuki.register(plugin=MemoryPlugin())
    tanuki.register(plugin=SchedulesPlugin())
    tanuki.register(plugin=SkillPackagesPlugin())
    tanuki.register(plugin=SlackPlugin())
    tanuki.register(plugin=BrowserPlugin())
    tanuki.register(plugin=DatadogPlugin())
    tanuki.register(plugin=GithubPlugin())
    tanuki.register(plugin=LinearPlugin())
    tanuki.register(plugin=SentryPlugin())
    tanuki.register(plugin=GoogleDrivePlugin())
    return tanuki


def run() -> None:
    build_tanuki().run()


if __name__ == "__main__":
    run()
