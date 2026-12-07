from dataclasses import dataclass

from tanuki.lib.prompts import GEPPETTO_SOUL
from tanuki.models.bot import Bot
from tanuki.schema.bot import BotCreate
from tanuki.tools.base import ToolGrant


@dataclass(frozen=True)
class BuiltinBot:
    draft: BotCreate
    grants: frozenset[ToolGrant]


GEPPETTO = BuiltinBot(
    draft=BotCreate(
        name="geppetto",
        display_name="Geppetto",
        description="Interviews people about the bot they want, then creates or changes it.",
        soul=GEPPETTO_SOUL,
    ),
    grants=frozenset({ToolGrant.BOT_BUILDER}),
)

BUILTIN_BOTS = {GEPPETTO.draft.name: GEPPETTO}


def builtin_grants(bot: Bot) -> frozenset[ToolGrant]:
    builtin = BUILTIN_BOTS.get(bot.name) if bot.builtin else None
    return frozenset() if builtin is None else builtin.grants
