from collections.abc import Mapping
from typing import ClassVar

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.turns.model_catalog import ModelCatalog
from tanuki.proto import BotAccessProtocol, BotRegistryProtocol
from tanuki.schema.access import (
    BotAccessLevel,
    BotBuilderAccess,
    BotBuilderGrant,
    BotBuilderRevoke,
    BotGrantListItem,
)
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
from tanuki.tools.base import Tool, ToolContext, ToolGrant, tool


class BotBuilderTool(Tool):
    external_write = False
    grant: ClassVar[ToolGrant | None] = ToolGrant.BOT_BUILDER

    def __init__(
        self,
        db: AsyncSession,
        registry: BotRegistryProtocol,
        access: BotAccessProtocol,
        models: ModelCatalog,
        tools: Mapping[str, str],
    ) -> None:
        self.db = db
        self.registry = registry
        self.access = access
        self.models = models
        self.tools = tools

    @tool(
        "List the bots the person you're talking to can reach, with each one's handle, display name, "
        "description, model, tools, config and avatar."
    )
    async def list_bots(self, context: ToolContext) -> list[BotBuilderListItem]:
        found = await self.registry.list_bots()
        allowed = found

        for user_id in context.participants:
            allowed = await self.access.accessible(bots=allowed, user_id=user_id)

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
            for bot in allowed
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
        "after the person confirms the full definition. The person you're talking to becomes its owner, "
        "and nobody else can use it until they share it."
    )
    async def create_bot(self, context: ToolContext, draft: BotBuilderCreate) -> BotDetail:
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

        if context.initiator_user_id is not None:
            await self.access.grant_owner(bot=created, user_id=context.initiator_user_id)

        return BotDetail.model_validate(created)

    @tool(
        "Change an existing bot, named in 'bot'. Omit fields that stay the same; a config you send "
        "replaces the whole config."
    )
    async def update_bot(self, context: ToolContext, update: BotBuilderUpdate) -> BotDetail:
        target = await self.registry.get_bot(name=update.bot)
        for user_id in context.participants:
            await self.access.require(bot=target, user_id=user_id, level=BotAccessLevel.EDIT)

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

    @tool("List who can use, change or own a bot, by email, and who gave each of them access.")
    async def list_access(self, context: ToolContext, target: BotBuilderAccess) -> list[BotGrantListItem]:
        bot = await self.registry.get_bot(name=target.bot)
        for user_id in context.participants:
            await self.access.require(bot=bot, user_id=user_id, level=BotAccessLevel.USE)

        return await self.access.list_grants(bot=bot)

    @tool(
        "Give someone access to a bot, by their work email. Only an owner of that bot can, and the "
        "email doesn't have to belong to anyone who has signed in to Tanuki yet."
    )
    async def grant_access(self, context: ToolContext, request: BotBuilderGrant) -> list[BotGrantListItem]:
        bot = await self.registry.get_bot(name=request.bot)
        for user_id in context.participants:
            await self.access.require(bot=bot, user_id=user_id, level=BotAccessLevel.OWNER)

        await self.access.grant(
            bot=bot, email=request.email, level=request.level, granted_by=context.initiator_user_id
        )
        return await self.access.list_grants(bot=bot)

    @tool("Take someone's access to a bot away. Only an owner of that bot can.")
    async def revoke_access(self, context: ToolContext, request: BotBuilderRevoke) -> list[BotGrantListItem]:
        bot = await self.registry.get_bot(name=request.bot)
        for user_id in context.participants:
            await self.access.require(bot=bot, user_id=user_id, level=BotAccessLevel.OWNER)

        await self.access.revoke(bot=bot, email=request.email, revoked_by=context.initiator_user_id)
        return await self.access.list_grants(bot=bot)
