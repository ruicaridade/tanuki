from typing import ClassVar

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.models import MODELS
from tanuki.proto.bot import BotRegistryProtocol
from tanuki.schema.bot import (
    BotCreate,
    BotDetail,
    BotListItem,
    BotModelListItem,
    BotPatch,
    BotUpdate,
)
from tanuki.tools.base import Tool, ToolGrant, tool


class BotBuilderTool(Tool):
    grant: ClassVar[ToolGrant | None] = ToolGrant.BOT_BUILDER

    def __init__(self, db: AsyncSession, registry: BotRegistryProtocol, default_model_id: str) -> None:
        self.db = db
        self.registry = registry
        self.default_model_id = default_model_id

    @tool("List every bot with its name, description, model id, tools, config and status.")
    async def list_bots(self) -> list[BotListItem]:
        found = await self.registry.list_bots()
        return [BotListItem.model_validate(bot) for bot in found]

    @tool(
        "List the models a bot can use, with the name to show people, the id to pass as model_id, a "
        "one-line summary, and which one is the default."
    )
    async def list_models(self) -> list[BotModelListItem]:
        return [
            BotModelListItem(
                name=choice.name,
                model_id=choice.model_id,
                summary=choice.summary,
                default=choice.model_id == self.default_model_id,
            )
            for choice in MODELS
        ]

    @tool("Create a bot. Call it only after the person confirms the full definition.")
    async def create_bot(self, draft: BotCreate) -> BotDetail:
        created = await self.registry.create_bot(draft=draft)
        return BotDetail.model_validate(created)

    @tool(
        "Change an existing bot, named in 'bot'. Omit fields that stay the same; a config you send "
        "replaces the whole config."
    )
    async def update_bot(self, update: BotUpdate) -> BotDetail:
        target = await self.registry.get_bot(name=update.bot)
        changes = BotPatch.model_validate(update.model_dump(exclude={"bot"}))
        updated = await self.registry.update_bot(bot=target, changes=changes)
        return BotDetail.model_validate(updated)
