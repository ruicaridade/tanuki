from dataclasses import dataclass

from tanuki.lib.prompts import BUILDER_SOUL
from tanuki.models.bot import Bot
from tanuki.schema.bot import BotCreate
from tanuki.tools.base import Tool
from tanuki.tools.bot import BotTool

STAY_SILENT = "stay_silent"


@dataclass(frozen=True)
class BuiltinBot:
    draft: BotCreate
    tools: tuple[type[Tool], ...]


BUILDER = BuiltinBot(
    draft=BotCreate(
        name="builder",
        description="Interviews people about the bot they want, then creates or changes it.",
        soul=BUILDER_SOUL,
    ),
    tools=(BotTool,),
)

BUILTIN_BOTS = {BUILDER.draft.name: BUILDER}


def builtin_tools(bot: Bot) -> tuple[type[Tool], ...]:
    builtin = BUILTIN_BOTS.get(bot.name) if bot.builtin else None
    return () if builtin is None else builtin.tools
