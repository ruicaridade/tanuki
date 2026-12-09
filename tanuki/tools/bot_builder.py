from collections.abc import Mapping
from typing import ClassVar

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.proto import BotRegistryProtocol
from tanuki.schema.bot import (
    BotBuilderCreate,
    BotBuilderListItem,
    BotBuilderUpdate,
    BotCreate,
    BotDetail,
    BotModelListItem,
    BotPatch,
    BotToolListItem,
)
from tanuki.services.model_catalog import ModelCatalog
from tanuki.tools.base import Tool, ToolGrant, tool


class BotBuilderTool(Tool):
    grant: ClassVar[ToolGrant | None] = ToolGrant.BOT_BUILDER

    def __init__(
        self, db: AsyncSession, registry: BotRegistryProtocol, models: ModelCatalog, tools: Mapping[str, str]
    ) -> None:
        self.db = db
        self.registry = registry
        self.models = models
        self.tools = tools

    @tool("List every bot with its handle, display name, description, model, tools, config and avatar.")
    async def list_bots(self) -> list[BotBuilderListItem]:
        found = await self.registry.list_bots()
        return [
            BotBuilderListItem(
                name=bot.name,
                display_name=bot.display_name,
                description=bot.description,
                model=self.models.name(model_id=bot.model_id),
                tools=list(bot.tools),
                config=bot.config,
                avatar=bot.avatar,
            )
            for bot in found
        ]

    @tool(
        "List the models a bot can use, by the name to show people, with a one-line summary and the default."
    )
    async def list_models(self) -> list[BotModelListItem]:
        return [
            BotModelListItem(
                name=entry.choice.name,
                summary=entry.choice.summary,
                best_for=entry.choice.best_for,
                alternatives=list(entry.choice.alternatives),
                default=entry.model_id == self.models.default_model_id,
            )
            for entry in self.models.listed()
        ]

    @tool("List the tools a bot can be given, by name, with what each does.")
    async def list_tools(self) -> list[BotToolListItem]:
        return [
            BotToolListItem(name=name, description=description) for name, description in self.tools.items()
        ]

    @tool(
        "Create a bot on the model the person chose, named exactly as list_models names it. Call it only "
        "after the person confirms the full definition."
    )
    async def create_bot(self, draft: BotBuilderCreate) -> BotDetail:
        created = await self.registry.create_bot(
            draft=BotCreate(
                name=draft.name,
                display_name=draft.display_name,
                description=draft.description,
                soul=draft.soul,
                model_id=self.models.named(name=draft.model),
                tools=draft.tools,
                config=draft.config,
                avatar=draft.avatar,
            )
        )
        return BotDetail.model_validate(created)

    @tool(
        "Change an existing bot, named in 'bot'. Omit fields that stay the same; a config you send "
        "replaces the whole config."
    )
    async def update_bot(self, update: BotBuilderUpdate) -> BotDetail:
        target = await self.registry.get_bot(name=update.bot)
        changes = BotPatch(
            name=update.name,
            display_name=update.display_name,
            description=update.description,
            soul=update.soul,
            model_id=None if update.model is None else self.models.named(name=update.model),
            tools=update.tools,
            config=update.config,
            avatar=update.avatar,
        )
        updated = await self.registry.update_bot(bot=target, changes=changes)
        return BotDetail.model_validate(updated)
