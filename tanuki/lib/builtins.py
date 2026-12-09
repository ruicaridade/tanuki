from dataclasses import dataclass

from tanuki.lib.prompts import GEPPETTO_TEMPLATE, render
from tanuki.models.bot import Bot
from tanuki.schema.avatar import (
    AvatarColor,
    AvatarEyes,
    AvatarGlasses,
    AvatarHat,
    AvatarMouth,
    AvatarShape,
    BotAvatar,
)
from tanuki.schema.bot import BotCreate
from tanuki.tools.base import ToolGrant
from tanuki.tools.bot_builder import BotBuilderTool


@dataclass(frozen=True)
class BuiltinBot:
    draft: BotCreate
    grants: frozenset[ToolGrant]


GEPPETTO = BuiltinBot(
    draft=BotCreate(
        name="geppetto",
        display_name="Geppetto",
        description="Interviews people about the bot they want, then creates or changes it.",
        soul=render(
            template=GEPPETTO_TEMPLATE,
            list_bots=BotBuilderTool.list_bots.__name__,
            list_models=BotBuilderTool.list_models.__name__,
            list_tools=BotBuilderTool.list_tools.__name__,
            create_bot=BotBuilderTool.create_bot.__name__,
            update_bot=BotBuilderTool.update_bot.__name__,
        ),
        avatar=BotAvatar(
            shape=AvatarShape.ROUND,
            color=AvatarColor.COCOA,
            eyes=AvatarEyes.OPEN,
            mouth=AvatarMouth.SMILE,
            glasses=AvatarGlasses.ROUND,
            hat=AvatarHat.BERET,
        ),
    ),
    grants=frozenset({ToolGrant.BOT_BUILDER}),
)

BUILTIN_BOTS = {GEPPETTO.draft.name: GEPPETTO}


def builtin_grants(bot: Bot) -> frozenset[ToolGrant]:
    builtin = BUILTIN_BOTS.get(bot.name) if bot.builtin else None
    return frozenset() if builtin is None else builtin.grants
