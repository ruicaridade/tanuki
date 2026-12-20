from base64 import b64encode
from collections import defaultdict
from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.avatars import compose_avatar
from tanuki.lib.model_catalog import ModelCatalog
from tanuki.lib.registry import PluginRegistry
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugins.interfaces.dashboard import queries
from tanuki.plugins.interfaces.dashboard.proto import DashboardProtocol
from tanuki.plugins.interfaces.dashboard.schema import (
    DashboardBot,
    ModelOption,
    WorkspaceDetail,
)
from tanuki.proto import BotAccessProtocol, BotRegistryProtocol, IdentityProtocol
from tanuki.schema.access import BotAccessLevel


class DashboardService(DashboardProtocol):
    def __init__(
        self,
        *,
        db: AsyncSession,
        models: ModelCatalog,
        plugins: PluginRegistry,
        bots: BotRegistryProtocol,
        access: BotAccessProtocol,
        identities: IdentityProtocol,
    ) -> None:
        self.db = db
        self.models = models
        self.plugins = plugins
        self.bots = bots
        self.access = access
        self.identities = identities

    async def _visible(self, user: User) -> list[tuple[Bot, BotAccessLevel]]:
        bots = await self.bots.list_bots()
        levels = await self.access.levels(bots=bots, user_id=user.id)
        return [(bot, levels[bot.id]) for bot in bots if bot.id in levels]

    @override
    async def workspace(self, user: User) -> WorkspaceDetail:
        visible = await self._visible(user=user)
        registry = self.plugins
        connections: defaultdict[UUID, list[str]] = defaultdict(list)
        for identifier, plugin in await queries.list_connections(
            db=self.db, bot_ids=[bot.id for bot, _ in visible]
        ):
            if plugin in registry.integrations:
                connections[identifier].append(plugin)
        bots = [
            DashboardBot(
                id=bot.id,
                level=level,
                builtin=bot.builtin,
                name=bot.name,
                display_name=bot.display_name,
                description=bot.description,
                model_id=bot.model_id,
                tools=bot.tools,
                config=bot.config,
                avatar=bot.avatar,
                portrait=b64encode(compose_avatar(avatar=bot.avatar).encode()).decode(),
                connections=connections[bot.id],
            )
            for bot, level in visible
        ]
        return WorkspaceDetail(
            user=self.identities.detail(user=user),
            bots=bots,
            plugins=sorted(registry.plugins),
            tools=sorted(registry.bot_tools),
            models=[
                ModelOption(
                    id=entry.model_id,
                    name=entry.choice.name,
                    worker_runtime=entry.runtime.name if entry.runtime.worker_harness is not None else None,
                )
                for entry in self.models.listed()
            ],
            default_model=self.models.default_model_id,
        )
