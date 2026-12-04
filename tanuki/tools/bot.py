from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.proto.bot import BotRegistryProtocol
from tanuki.schema.bot import BotCreate, BotDetail, BotListItem, BotPatch, BotUpdate
from tanuki.tools.base import Tool, describe


class BotTool(Tool):
    def __init__(self, db: AsyncSession, registry: BotRegistryProtocol) -> None:
        self.db = db
        self.registry = registry

    @describe("List every bot with its name, description, tools and status.")
    async def list_bots(self) -> list[BotListItem]:
        found = await self.registry.list_bots()
        await self.db.commit()
        return [BotListItem.model_validate(bot) for bot in found]

    @describe("Create a bot. Call it only after the person confirms the full definition.")
    async def create_bot(self, draft: BotCreate) -> BotDetail:
        created = await self.registry.create_bot(draft=draft)
        await self.db.commit()
        return BotDetail.model_validate(created)

    @describe("Change an existing bot, named in 'bot'. Omit fields that stay the same.")
    async def update_bot(self, update: BotUpdate) -> BotDetail:
        target = await self.registry.get_bot(name=update.bot)
        changes = BotPatch.model_validate(update.model_dump(exclude={"bot"}))
        updated = await self.registry.update_bot(bot=target, changes=changes)
        await self.db.commit()
        return BotDetail.model_validate(updated)
