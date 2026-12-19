from dataclasses import dataclass

from tanuki.lib.prompts import GEPPETTO_TEMPLATE, render
from tanuki.models.bot import Bot
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.avatar import (
    AvatarAnimal,
    AvatarColor,
    AvatarEyes,
    AvatarGlasses,
    AvatarHat,
    AvatarMouth,
    BotAvatar,
)
from tanuki.schema.bot import BotConfig, BotCreate, BotThinking
from tanuki.tools.base import ToolGrant
from tanuki.tools.bot_builder import BotBuilderTool
from tanuki.tools.connection import ConnectionTool


@dataclass(frozen=True)
class BuiltinBot:
    draft: BotCreate
    grants: frozenset[ToolGrant]
    open_to_everyone: BotAccessLevel | None = None


GEPPETTO = BuiltinBot(
    draft=BotCreate(
        name="geppetto",
        display_name="Geppetto",
        config=BotConfig(thinking=BotThinking.DEEP),
        description="Interviews people about the bot they want, then creates or changes it.",
        soul=render(
            template=GEPPETTO_TEMPLATE,
            list_bots=BotBuilderTool.list_bots.__name__,
            list_models=BotBuilderTool.list_models.__name__,
            list_tools=BotBuilderTool.list_tools.__name__,
            create_bot=BotBuilderTool.create_bot.__name__,
            update_bot=BotBuilderTool.update_bot.__name__,
            list_access=BotBuilderTool.list_access.__name__,
            grant_access=BotBuilderTool.grant_access.__name__,
            revoke_access=BotBuilderTool.revoke_access.__name__,
            list_connection_types=ConnectionTool.list_connection_types.__name__,
            list_connections=ConnectionTool.list_connections.__name__,
            list_bot_connections=ConnectionTool.list_bot_connections.__name__,
            connect_bot=ConnectionTool.connect_bot.__name__,
            disconnect_bot=ConnectionTool.disconnect_bot.__name__,
        ),
        avatar=BotAvatar(
            animal=AvatarAnimal.TANUKI,
            color=AvatarColor.COCOA,
            eyes=AvatarEyes.OPEN,
            mouth=AvatarMouth.SMILE,
            glasses=AvatarGlasses.ROUND,
            hat=AvatarHat.BERET,
        ),
    ),
    grants=frozenset({ToolGrant.BOT_BUILDER}),
    open_to_everyone=BotAccessLevel.USE,
)

BUILTIN_BOTS = {GEPPETTO.draft.name: GEPPETTO}


def builtin_grants(bot: Bot) -> frozenset[ToolGrant]:
    builtin = _builtin(bot=bot)
    return frozenset() if builtin is None else builtin.grants


def builtin_open_level(bot: Bot) -> BotAccessLevel | None:
    builtin = _builtin(bot=bot)
    return None if builtin is None else builtin.open_to_everyone


def _builtin(bot: Bot) -> BuiltinBot | None:
    return BUILTIN_BOTS.get(bot.name) if bot.builtin else None
