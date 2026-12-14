from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.proto import SubscriptionCatalogProtocol, SubscriptionManageProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.subscription import (
    SubscriptionCreate,
    SubscriptionDelete,
    SubscriptionDetail,
    SubscriptionOrigin,
    SubscriptionTypeListItem,
)
from tanuki.tools.base import Tool, ToolContext, tool


class SubscriptionTool(Tool):
    external_write = False

    def __init__(
        self,
        db: AsyncSession,
        subscriptions: SubscriptionManageProtocol,
        catalog: SubscriptionCatalogProtocol,
    ) -> None:
        self.db = db
        self.subscriptions = subscriptions
        self.catalog = catalog

    @tool("List the kinds of events you can subscribe to, with the fields a filter can use.")
    async def list_event_types(self) -> list[SubscriptionTypeListItem]:
        return self.catalog.subscribable_types()

    @tool("List the events that start a turn for you and who created each subscription.")
    async def list_subscriptions(self, context: ToolContext) -> list[SubscriptionDetail]:
        found = await self.subscriptions.list_subscriptions(bot=context.bot)
        return [SubscriptionDetail.model_validate(subscription) for subscription in found]

    @tool(
        "Subscribe to events, so each matching event starts a turn for you. Filter on the event's fields, "
        "for example channel_id equals the channel you were asked about, and put what to do in instruction. "
        "Set delivery to none when your reply shouldn't be posted where the event happened.",
        level=BotAccessLevel.EDIT,
    )
    async def subscribe(self, context: ToolContext, draft: SubscriptionCreate) -> SubscriptionDetail:
        created = await self.subscriptions.subscribe(
            bot=context.bot,
            draft=draft,
            origin=SubscriptionOrigin.BOT,
            created_by=context.actor_id,
            created_by_user_id=context.initiator_user_id,
        )
        return SubscriptionDetail.model_validate(created)

    @tool(
        "Remove a user-created or bot-created subscription. System rules are read-only.",
        level=BotAccessLevel.EDIT,
    )
    async def unsubscribe(self, context: ToolContext, target: SubscriptionDelete) -> list[SubscriptionDetail]:
        await self.subscriptions.unsubscribe(
            bot=context.bot,
            subscription_id=target.subscription_id,
            deleted_by=context.actor_id,
            deleted_by_user_id=context.initiator_user_id,
        )
        found = await self.subscriptions.list_subscriptions(bot=context.bot)
        return [SubscriptionDetail.model_validate(subscription) for subscription in found]
