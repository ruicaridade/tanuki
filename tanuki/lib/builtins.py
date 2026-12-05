from dataclasses import dataclass

from tanuki.lib.prompts import BUILDER_SOUL
from tanuki.models.bot import Bot
from tanuki.schema.bot import BotChannel, BotCreate
from tanuki.tools.base import Tool
from tanuki.tools.bot import BotTool
from tanuki.tools.event import EventTool
from tanuki.tools.profile import ProfileTool

STAY_SILENT = "stay_silent"

SHARED_TOOLS: tuple[type[Tool], ...] = (ProfileTool,)
CHANNEL_TOOLS: dict[BotChannel, tuple[type[Tool], ...]] = {BotChannel.API: (), BotChannel.EVENT: (EventTool,)}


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


def bot_tools(bot: Bot, channel: BotChannel) -> tuple[type[Tool], ...]:
    builtin = BUILTIN_BOTS.get(bot.name) if bot.builtin else None
    own = () if builtin is None else builtin.tools
    return (*SHARED_TOOLS, *own, *CHANNEL_TOOLS[channel])
