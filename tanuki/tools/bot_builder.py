from typing import ClassVar

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.models import MODEL_CHOICES, MODEL_NAMES, MODELS
from tanuki.proto.bot import BotRegistryProtocol
from tanuki.schema.bot import (
    BotBuilderCreate,
    BotBuilderListItem,
    BotBuilderUpdate,
    BotCreate,
    BotDetail,
    BotModelListItem,
    BotPatch,
    BotTool,
)
from tanuki.tools.base import Tool, ToolGrant, tool


class BotBuilderTool(Tool):
    grant: ClassVar[ToolGrant | None] = ToolGrant.BOT_BUILDER

    def __init__(self, db: AsyncSession, registry: BotRegistryProtocol, default_model_id: str) -> None:
        self.db = db
        self.registry = registry
        self.default_model_id = default_model_id

    @tool(
        "List every bot with its handle, display name, description, model, tools, config, avatar and status."
    )
    async def list_bots(self) -> list[BotBuilderListItem]:
        found = await self.registry.list_bots()
        return [
            BotBuilderListItem(
                name=bot.name,
                display_name=bot.display_name,
                description=bot.description,
                model=self._model_name(model_id=bot.model_id),
                tools=[BotTool(item) for item in bot.tools],
                config=bot.config,
                avatar=bot.avatar,
                status=bot.status,
            )
            for bot in found
        ]

    @tool(
        "List the models a bot can use, by the name to show people, with a one-line summary and the default."
    )
    async def list_models(self) -> list[BotModelListItem]:
        return [
            BotModelListItem(
                name=choice.name,
                summary=choice.summary,
                best_for=choice.best_for,
                alternatives=list(choice.alternatives),
                default=choice.model_id == self.default_model_id,
            )
            for choice in MODELS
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
                model_id=MODEL_NAMES[draft.model].model_id,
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
            model_id=None if update.model is None else MODEL_NAMES[update.model].model_id,
            tools=update.tools,
            config=update.config,
            avatar=update.avatar,
        )
        updated = await self.registry.update_bot(bot=target, changes=changes)
        return BotDetail.model_validate(updated)

    def _model_name(self, model_id: str) -> str:
        choice = MODEL_CHOICES.get(model_id)
        return model_id if choice is None else choice.name
