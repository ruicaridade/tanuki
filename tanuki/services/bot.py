import logging
from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.bot import (
    BotExistsError,
    BotModelError,
    BotNotFoundError,
    BotNotReadyError,
    BuiltinBotError,
)
from tanuki.errors.harness import HarnessBusyError, HarnessProvisionError
from tanuki.lib.avatars import default_avatar
from tanuki.lib.builtins import BUILTIN_BOTS, BuiltinBot
from tanuki.lib.models import MODEL_CHOICES
from tanuki.models.bot import Bot
from tanuki.proto.bot import BotProvisionProtocol, BotRegistryProtocol
from tanuki.proto.event import EventSinkProtocol
from tanuki.proto.harness import HarnessProvisionProtocol
from tanuki.queries import bot as bots
from tanuki.schema.bot import BotCreate, BotPatch, BotProfilePatch, BotStatus
from tanuki.schema.events.bot import (
    BotAvatarChanged,
    BotCreated,
    BotDeleted,
    BotHarnessRequested,
    BotMemoryRequested,
    BotUpdated,
)
from tanuki.schema.harness import HarnessMemoryStatus, HarnessState, HarnessStatus

PENDING_STATUSES = (BotStatus.CREATING, BotStatus.UPDATING)
PENDING_MEMORY = (HarnessMemoryStatus.CREATING, HarnessMemoryStatus.UPDATING)
HARNESS_STATUSES = {
    HarnessStatus.CREATING: BotStatus.CREATING,
    HarnessStatus.UPDATING: BotStatus.UPDATING,
    HarnessStatus.READY: BotStatus.READY,
    HarnessStatus.CREATE_FAILED: BotStatus.FAILED,
    HarnessStatus.UPDATE_FAILED: BotStatus.FAILED,
    HarnessStatus.DELETING: BotStatus.FAILED,
    HarnessStatus.DELETE_FAILED: BotStatus.FAILED,
}

logger = logging.getLogger(__name__)


def default_display_name(name: str) -> str:
    return name.replace("_", " ").title()


class BotService(BotRegistryProtocol, BotProvisionProtocol):
    def __init__(
        self,
        db: AsyncSession,
        provisioner: HarnessProvisionProtocol,
        events: EventSinkProtocol,
        default_model_id: str,
    ) -> None:
        self.db = db
        self.provisioner = provisioner
        self.events = events
        self.default_model_id = default_model_id

    @override
    async def list_bots(self) -> list[Bot]:
        found = list(await bots.list_bots(db=self.db))

        for bot in found:
            await self._refresh_pending(bot=bot)

        return found

    @override
    async def get_bot(self, name: str) -> Bot:
        if not await bots.exists_bot(db=self.db, name=name):
            raise BotNotFoundError(name=name)

        bot = await bots.get_bot(db=self.db, name=name)
        await self._refresh_pending(bot=bot)
        return bot

    @override
    async def find_bot(self, bot_id: UUID) -> Bot | None:
        if not await bots.exists_bot_id(db=self.db, bot_id=bot_id):
            return None

        bot = await bots.get_bot_by_id(db=self.db, bot_id=bot_id)
        await self._refresh_pending(bot=bot)
        return bot

    @override
    async def create_bot(self, draft: BotCreate) -> Bot:
        if draft.name in BUILTIN_BOTS or await bots.exists_bot(db=self.db, name=draft.name):
            raise BotExistsError(name=draft.name)

        model_id = draft.model_id or self.default_model_id
        self._require_model(model_id=model_id)

        bot = await bots.create_bot(
            db=self.db,
            name=draft.name,
            display_name=draft.display_name or default_display_name(name=draft.name),
            description=draft.description,
            soul=draft.soul,
            model_id=model_id,
            tools=[tool.value for tool in draft.tools],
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
        harness_changed = model_id != bot.model_id or config.thinking is not bot.config.thinking
        avatar = bot.avatar if changes.avatar is None else changes.avatar
        avatar_changed = avatar != bot.avatar

        if model_id != bot.model_id:
            self._require_model(model_id=model_id)

        updated = await bots.update_bot_definition(
            db=self.db,
            bot=bot,
            name=bot.name if changes.name is None else changes.name,
            display_name=bot.display_name if changes.display_name is None else changes.display_name,
            description=bot.description if changes.description is None else changes.description,
            soul=bot.soul if changes.soul is None else changes.soul,
            model_id=model_id,
            tools=bot.tools if changes.tools is None else [tool.value for tool in changes.tools],
            config=config,
            avatar=avatar,
        )
        await self.events.emit(
            event=BotUpdated(bot_id=bot.id, name=updated.name, harness_changed=harness_changed)
        )

        if avatar_changed:
            await self._announce_avatar(bot=updated)

        return updated

    @override
    async def update_profile(self, bot: Bot, profile: BotProfilePatch) -> Bot:
        if bot.builtin:
            raise BuiltinBotError(name=bot.name)

        await self._require_free_name(bot=bot, name=profile.name)
        config = bot.config if profile.config is None else profile.config
        harness_changed = config.thinking is not bot.config.thinking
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
        await self.events.emit(
            event=BotUpdated(bot_id=bot.id, name=updated.name, harness_changed=harness_changed)
        )

        if avatar_changed:
            await self._announce_avatar(bot=updated)

        return updated

    @override
    async def delete_bot(self, bot: Bot) -> None:
        if bot.builtin:
            raise BuiltinBotError(name=bot.name)

        deleted = BotDeleted(bot_id=bot.id, name=bot.name, harness_id=bot.harness_id, memory_id=bot.memory_id)
        await bots.delete_bot(db=self.db, bot=bot)
        await self.events.emit(event=deleted)

    @override
    async def ensure_ready(self, bot: Bot) -> None:
        await self._refresh_pending(bot=bot)

        if bot.status is not BotStatus.READY or bot.harness_arn is None:
            raise BotNotReadyError(name=bot.name, status=bot.status)

    @override
    async def sync_builtins(self) -> None:
        for builtin in BUILTIN_BOTS.values():
            await self._sync_builtin(builtin=builtin)

    @override
    async def provision(self, bot: Bot) -> None:
        try:
            if bot.memory_id is None:
                memory = await self.provisioner.create_memory(bot=bot)
                await bots.update_bot_memory(
                    db=self.db, bot=bot, memory_id=memory.memory_id, memory_arn=memory.arn
                )
                await self.events.emit(event=BotMemoryRequested(bot_id=bot.id, name=bot.name))
                return

            memory = await self.provisioner.get_memory(memory_id=bot.memory_id)

            if memory.status in PENDING_MEMORY:
                await self.events.emit(event=BotMemoryRequested(bot_id=bot.id, name=bot.name))
                return

            if memory.status is not HarnessMemoryStatus.ACTIVE:
                raise HarnessProvisionError(reason=memory.failure_reason or f"bot memory is {memory.status}")

            if bot.harness_id is None:
                state = await self.provisioner.create_harness(bot=bot)
            else:
                state = await self.provisioner.update_harness(bot=bot)
        except HarnessProvisionError as error:
            logger.warning("bot harness provisioning failed", extra={"bot": bot.name, "reason": error.reason})
            await bots.update_bot_harness(
                db=self.db,
                bot=bot,
                status=BotStatus.FAILED,
                failure_reason=error.reason,
                harness_id=bot.harness_id,
                harness_arn=bot.harness_arn,
            )
            return

        await self._record(bot=bot, state=state)

        if bot.status in PENDING_STATUSES:
            await self.events.emit(event=BotHarnessRequested(bot_id=bot.id, name=bot.name))

    @override
    async def remove_harness(self, harness_id: str) -> None:
        await self.provisioner.delete_harness(harness_id=harness_id)

    @override
    async def remove_memory(self, memory_id: str) -> None:
        await self.provisioner.delete_memory(memory_id=memory_id)

    @override
    async def reconcile_harnesses(self) -> None:
        for bot in await bots.list_bots(db=self.db):
            if bot.harness_id is None or bot.status is not BotStatus.READY:
                continue

            try:
                stale = bot.memory_id is None or await self.provisioner.needs_update(bot=bot)
            except HarnessProvisionError as error:
                logger.warning("bot harness check failed", extra={"bot": bot.name, "reason": error.reason})
                continue

            if not stale:
                continue

            try:
                await self.provision(bot=bot)
            except HarnessBusyError:
                logger.info("bot harness is busy, leaving it to its update", extra={"bot": bot.name})

    @override
    async def refresh_harness(self, bot_id: UUID) -> bool:
        bot = await self.find_bot(bot_id=bot_id)
        return bot is not None and bot.status in PENDING_STATUSES

    @override
    async def refresh_memory(self, bot_id: UUID) -> bool:
        bot = await self.find_bot(bot_id=bot_id)

        if bot is None or bot.memory_id is None:
            return False

        memory = await self.provisioner.get_memory(memory_id=bot.memory_id)

        if memory.status in PENDING_MEMORY:
            return True

        await self.provision(bot=bot)
        return False

    async def _sync_builtin(self, builtin: BuiltinBot) -> None:
        draft = builtin.draft
        model_id = draft.model_id or self.default_model_id
        tools = [tool.value for tool in draft.tools]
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
        model_unchanged = bot.model_id == model_id and bot.config.thinking is draft.config.thinking
        definition_unchanged = model_unchanged and (
            bot.display_name,
            bot.description,
            bot.soul,
            bot.tools,
            bot.config,
        ) == (
            display_name,
            draft.description,
            draft.soul,
            tools,
            draft.config,
        )
        harness_healthy = bot.harness_id is not None and bot.status is not BotStatus.FAILED
        avatar_changed = avatar != bot.avatar

        if definition_unchanged and harness_healthy and not avatar_changed:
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
        await self.events.emit(
            event=BotUpdated(
                bot_id=bot.id, name=bot.name, harness_changed=not model_unchanged or not harness_healthy
            ),
        )

        if avatar_changed:
            await self._announce_avatar(bot=bot)

    async def _announce_avatar(self, bot: Bot) -> None:
        await self.events.emit(event=BotAvatarChanged(bot_id=bot.id, name=bot.name, avatar=bot.avatar))

    def _require_model(self, model_id: str) -> None:
        if model_id not in MODEL_CHOICES and model_id != self.default_model_id:
            raise BotModelError(model_id=model_id)

    async def _require_free_name(self, bot: Bot, name: str | None) -> None:
        if name is None or name == bot.name:
            return

        if name in BUILTIN_BOTS or await bots.exists_bot(db=self.db, name=name):
            raise BotExistsError(name=name)

    async def _refresh_pending(self, bot: Bot) -> None:
        if bot.status not in PENDING_STATUSES or bot.harness_id is None:
            return

        try:
            state = await self.provisioner.get_harness(bot=bot)
        except HarnessProvisionError as error:
            logger.warning("bot harness status check failed", extra={"bot": bot.name, "reason": error.reason})
            return

        await self._record(bot=bot, state=state)

    async def _record(self, bot: Bot, state: HarnessState) -> None:
        await bots.update_bot_harness(
            db=self.db,
            bot=bot,
            status=HARNESS_STATUSES[state.status],
            failure_reason=state.failure_reason,
            harness_id=state.harness_id,
            harness_arn=state.arn,
        )
