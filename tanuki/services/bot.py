from collections.abc import Mapping
from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.bot import (
    BotExistsError,
    BotModelError,
    BotNotFoundError,
    BotToolError,
    BuiltinBotError,
)
from tanuki.lib.avatars import default_avatar
from tanuki.lib.builtins import BUILTIN_BOTS, BuiltinBot
from tanuki.models.bot import Bot
from tanuki.proto import BotRegistryProtocol, BotSyncProtocol
from tanuki.queries import bot as bots
from tanuki.schema.bot import BotCreate, BotPatch, BotProfilePatch
from tanuki.schema.events.bot import BotAvatarChanged, BotCreated, BotDeleted, BotUpdated
from tanuki.services.events import EventSink
from tanuki.services.model_catalog import ModelCatalog


def default_display_name(name: str) -> str:
    return name.replace("_", " ").title()


class BotService(BotRegistryProtocol, BotSyncProtocol):
    def __init__(
        self,
        db: AsyncSession,
        events: EventSink,
        models: ModelCatalog,
        tools: Mapping[str, str],
    ) -> None:
        self.db = db
        self.events = events
        self.models = models
        self.tools = tools

    @override
    async def list_bots(self) -> list[Bot]:
        return list(await bots.list_bots(db=self.db))

    @override
    async def get_bot(self, name: str) -> Bot:
        if not await bots.exists_bot(db=self.db, name=name):
            raise BotNotFoundError(name=name)

        return await bots.get_bot(db=self.db, name=name)

    @override
    async def find_bot(self, bot_id: UUID) -> Bot | None:
        if not await bots.exists_bot_id(db=self.db, bot_id=bot_id):
            return None

        return await bots.get_bot_by_id(db=self.db, bot_id=bot_id)

    @override
    async def create_bot(self, draft: BotCreate) -> Bot:
        if draft.name in BUILTIN_BOTS or await bots.exists_bot(db=self.db, name=draft.name):
            raise BotExistsError(name=draft.name)

        model_id = draft.model_id or self.models.default_model_id
        self._require_model(model_id=model_id)
        self._require_tools(tools=draft.tools)

        bot = await bots.create_bot(
            db=self.db,
            name=draft.name,
            display_name=draft.display_name or default_display_name(name=draft.name),
            description=draft.description,
            soul=draft.soul,
            model_id=model_id,
            tools=list(draft.tools),
            config=draft.config,
            avatar=draft.avatar or default_avatar(name=draft.name),
            builtin=False,
        )
        await self.events.emit(event=BotCreated(bot_id=bot.id, name=bot.name))
        await self._announce_avatar(bot=bot)
        return bot

    @override
    async def update_bot(self, bot: Bot, changes: BotPatch) -> Bot:
        if bot.builtin:
            raise BuiltinBotError(name=bot.name)

        await self._require_free_name(bot=bot, name=changes.name)
        model_id = bot.model_id if changes.model_id is None else changes.model_id
        config = bot.config if changes.config is None else changes.config
        avatar = bot.avatar if changes.avatar is None else changes.avatar
        avatar_changed = avatar != bot.avatar

        if model_id != bot.model_id:
            self._require_model(model_id=model_id)

        if changes.tools is not None:
            self._require_tools(tools=changes.tools)

        updated = await bots.update_bot_definition(
            db=self.db,
            bot=bot,
            name=bot.name if changes.name is None else changes.name,
            display_name=bot.display_name if changes.display_name is None else changes.display_name,
            description=bot.description if changes.description is None else changes.description,
            soul=bot.soul if changes.soul is None else changes.soul,
            model_id=model_id,
            tools=bot.tools if changes.tools is None else list(changes.tools),
            config=config,
            avatar=avatar,
        )
        await self.events.emit(event=BotUpdated(bot_id=bot.id, name=updated.name))

        if avatar_changed:
            await self._announce_avatar(bot=updated)

        return updated

    @override
    async def update_profile(self, bot: Bot, profile: BotProfilePatch) -> Bot:
        if bot.builtin:
            raise BuiltinBotError(name=bot.name)

        await self._require_free_name(bot=bot, name=profile.name)
        config = bot.config if profile.config is None else profile.config
        avatar = bot.avatar if profile.avatar is None else profile.avatar
        avatar_changed = avatar != bot.avatar

        updated = await bots.update_bot_definition(
            db=self.db,
            bot=bot,
            name=bot.name if profile.name is None else profile.name,
            display_name=bot.display_name if profile.display_name is None else profile.display_name,
            description=bot.description if profile.description is None else profile.description,
            soul=bot.soul,
            model_id=bot.model_id,
            tools=bot.tools,
            config=config,
            avatar=avatar,
        )
        await self.events.emit(event=BotUpdated(bot_id=bot.id, name=updated.name))

        if avatar_changed:
            await self._announce_avatar(bot=updated)

        return updated

    @override
    async def delete_bot(self, bot: Bot) -> None:
        if bot.builtin:
            raise BuiltinBotError(name=bot.name)

        deleted = BotDeleted(bot_id=bot.id, name=bot.name)
        await bots.delete_bot(db=self.db, bot=bot)
        await self.events.emit(event=deleted)

    @override
    async def sync_builtins(self) -> None:
        for builtin in BUILTIN_BOTS.values():
            await self._sync_builtin(builtin=builtin)

    async def _sync_builtin(self, builtin: BuiltinBot) -> None:
        draft = builtin.draft
        model_id = draft.model_id or self.models.default_model_id
        tools = list(draft.tools)
        display_name = draft.display_name or default_display_name(name=draft.name)
        avatar = draft.avatar or default_avatar(name=draft.name)

        if not await bots.exists_bot(db=self.db, name=draft.name):
            bot = await bots.create_bot(
                db=self.db,
                name=draft.name,
                display_name=display_name,
                description=draft.description,
                soul=draft.soul,
                model_id=model_id,
                tools=tools,
                config=draft.config,
                avatar=avatar,
                builtin=True,
            )
            await self.events.emit(event=BotCreated(bot_id=bot.id, name=bot.name))
            await self._announce_avatar(bot=bot)
            return

        bot = await bots.get_bot(db=self.db, name=draft.name)
        definition_unchanged = (
            bot.model_id,
            bot.display_name,
            bot.description,
            bot.soul,
            bot.tools,
            bot.config,
        ) == (
            model_id,
            display_name,
            draft.description,
            draft.soul,
            tools,
            draft.config,
        )
        avatar_changed = avatar != bot.avatar

        if definition_unchanged and not avatar_changed:
            return

        await bots.update_bot_definition(
            db=self.db,
            bot=bot,
            name=draft.name,
            display_name=display_name,
            description=draft.description,
            soul=draft.soul,
            model_id=model_id,
            tools=tools,
            config=draft.config,
            avatar=avatar,
        )
        await self.events.emit(event=BotUpdated(bot_id=bot.id, name=bot.name))

        if avatar_changed:
            await self._announce_avatar(bot=bot)

    async def _announce_avatar(self, bot: Bot) -> None:
        await self.events.emit(event=BotAvatarChanged(bot_id=bot.id, name=bot.name, avatar=bot.avatar))

    def _require_model(self, model_id: str) -> None:
        if not self.models.exists(model_id=model_id):
            raise BotModelError(model_id=model_id)

    def _require_tools(self, tools: list[str]) -> None:
        for name in tools:
            if name not in self.tools:
                raise BotToolError(name=name)

    async def _require_free_name(self, bot: Bot, name: str | None) -> None:
        if name is None or name == bot.name:
            return

        if name in BUILTIN_BOTS or await bots.exists_bot(db=self.db, name=name):
            raise BotExistsError(name=name)
