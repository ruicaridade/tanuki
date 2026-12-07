from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.proto.bot import BotRegistryProtocol
from tanuki.schema.bot import BotDetail, BotProfilePatch
from tanuki.tools.base import Tool, ToolContext, describe


class ProfileTool(Tool):
    def __init__(self, db: AsyncSession, registry: BotRegistryProtocol) -> None:
        self.db = db
        self.registry = registry

    @describe(
        "Change your own name, description or config when someone asks you to. "
        "Omit fields that stay the same; a config you send replaces the whole config."
    )
    async def update_profile(self, context: ToolContext, profile: BotProfilePatch) -> BotDetail:
        updated = await self.registry.update_profile(bot=context.bot, profile=profile)
        await self.db.commit()
        return BotDetail.model_validate(updated)
