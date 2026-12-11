from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.proto import BotRegistryProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.bot import BotDetail, BotProfilePatch
from tanuki.tools.base import Tool, ToolContext, tool


class ProfileTool(Tool):
    external_write = False

    def __init__(self, db: AsyncSession, registry: BotRegistryProtocol) -> None:
        self.db = db
        self.registry = registry

    @tool(
        "Change your own display name, handle, description or config when someone asks you to. "
        "Omit fields that stay the same; a config you send replaces the whole config.",
        level=BotAccessLevel.EDIT,
    )
    async def update_profile(self, context: ToolContext, profile: BotProfilePatch) -> BotDetail:
        updated = await self.registry.update_profile(bot=context.bot, profile=profile)
        return BotDetail.model_validate(updated)
