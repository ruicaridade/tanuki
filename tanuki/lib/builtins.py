from dataclasses import dataclass

from tanuki.lib.prompts import GEPPETTO_SOUL
from tanuki.models.bot import Bot
from tanuki.schema.bot import BotCreate
from tanuki.tools.base import Tool
from tanuki.tools.bot import BotTool


@dataclass(frozen=True)
class BuiltinBot:
    draft: BotCreate
    tools: tuple[type[Tool], ...]


GEPPETTO = BuiltinBot(
    draft=BotCreate(
        name="geppetto",
        description="Interviews people about the bot they want, then creates or changes it.",
        soul=GEPPETTO_SOUL,
    ),
    tools=(BotTool,),
)

BUILTIN_BOTS = {GEPPETTO.draft.name: GEPPETTO}


def builtin_tools(bot: Bot) -> tuple[type[Tool], ...]:
    builtin = BUILTIN_BOTS.get(bot.name) if bot.builtin else None
    return () if builtin is None else builtin.tools
