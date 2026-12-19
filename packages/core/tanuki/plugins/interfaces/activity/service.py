from datetime import timedelta
from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.plugin import TurnSource
from tanuki.lib.registry import PluginRegistry
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugins.interfaces.activity import queries
from tanuki.plugins.interfaces.activity.proto import ActivityProtocol
from tanuki.plugins.interfaces.activity.schema import (
    EventListItem,
    TurnListItem,
    TurnScope,
    UsageDetail,
    UsageListItem,
)
from tanuki.proto import BotAccessProtocol, BotRegistryProtocol
from tanuki.schema.access import BotAccessLevel

PAGE_SIZE = 40


class ActivityService(ActivityProtocol):
    def __init__(
        self,
        *,
        db: AsyncSession,
        plugins: PluginRegistry,
        bots: BotRegistryProtocol,
        access: BotAccessProtocol,
    ) -> None:
        self.db = db
        self.plugins = plugins
        self.bots = bots
        self.access = access

    async def _visible(self, user: User) -> list[tuple[Bot, BotAccessLevel]]:
        bots = await self.bots.list_bots()
        levels = await self.access.levels(bots=bots, user_id=user.id)
        return [(bot, levels[bot.id]) for bot in bots if bot.id in levels]

    async def _identifiers(self, user: User, bot_id: UUID | None) -> list[str]:
        return [
            str(bot.id) for bot, _ in await self._visible(user=user) if bot_id is None or bot.id == bot_id
        ]

    @override
    async def events(self, user: User, bot_id: UUID | None, before: UUID | None) -> list[EventListItem]:
        identifiers = await self._identifiers(user=user, bot_id=bot_id)
        rows = await queries.list_events(
            db=self.db,
            bot_ids=identifiers,
            event_types=[event.type for event in self.plugins.events.types.values() if event.activity],
            before=before,
            limit=PAGE_SIZE,
        )
        return [
            EventListItem(id=identifier, bot_id=UUID(owner), type=kind, occurred_at=at, correlation_id=chain)
            for identifier, owner, kind, at, chain in rows
        ]

    async def _turn_scope(self, user: User, bot_id: UUID | None, days: int | None) -> TurnScope:
        visible = [
            (str(bot.id), level)
            for bot, level in await self._visible(user=user)
            if bot_id is None or bot.id == bot_id
        ]
        return TurnScope(
            automation_sources=[
                source
                for plugin in self.plugins.plugins.values()
                if isinstance(plugin, TurnSource) and plugin.show_instructions_to_editors
                for source in (plugin.name, *plugin.previous_names)
            ],
            since=utc_now() - timedelta(days=days) if days is not None else None,
            bot_ids=[identifier for identifier, _ in visible],
            editable=[identifier for identifier, level in visible if level != BotAccessLevel.USE],
        )

    @override
    async def usage(self, user: User, bot_id: UUID | None, days: int) -> UsageDetail:
        scope = await self._turn_scope(user=user, bot_id=bot_id, days=days)
        rows = await queries.list_usage(db=self.db, scope=scope)
        total, *bots = [UsageListItem.model_validate(row) for row in rows]
        return UsageDetail(total=total, bots=bots)

    @override
    async def turns(
        self, user: User, bot_id: UUID | None, before: UUID | None, days: int | None = None
    ) -> list[TurnListItem]:
        scope = await self._turn_scope(user=user, bot_id=bot_id, days=days)
        rows = await queries.list_turns(
            db=self.db,
            scope=scope,
            before=before,
            limit=PAGE_SIZE,
        )
        return [TurnListItem.model_validate(row) for row in rows]
