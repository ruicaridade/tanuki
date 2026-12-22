from dataclasses import dataclass
from textwrap import shorten
from typing import override
from uuid import UUID

from pydantic import JsonValue, TypeAdapter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventSink
from tanuki.models.subscription import Subscription
from tanuki.plugin.replies import ReplyChannel
from tanuki.proto import NoticeProtocol, SubscriptionCatalogProtocol
from tanuki.queries import subscription as subscriptions
from tanuki.schema.conversation import Conversation
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotNoticeRequested, BotTurnEvent, BotTurnRequested, TurnDelivery
from tanuki.schema.subscription import SubscriptionOrigin

INSTRUCTION_LENGTH = 80
AUTOMATION = 'About the automation you set up here ("{instruction}"): {text}'
UNNAMED_AUTOMATION = "About the automation you set up here: {text}"
PAYLOAD: TypeAdapter[dict[str, JsonValue]] = TypeAdapter(dict[str, JsonValue])


@dataclass(frozen=True)
class Audience:
    conversation: Conversation
    occasion: str
    automation: Subscription | None = None

    def address(self, text: str) -> str:
        if self.automation is None:
            return text

        instruction = shorten(self.automation.instruction or "", width=INSTRUCTION_LENGTH, placeholder="…")

        if not instruction:
            return UNNAMED_AUTOMATION.format(text=text)

        return AUTOMATION.format(instruction=instruction, text=text)


class NoticeService(NoticeProtocol):
    def __init__(self, db: AsyncSession, events: EventSink, catalog: SubscriptionCatalogProtocol) -> None:
        self.db = db
        self.events = events
        self.catalog = catalog

    @override
    async def find_home(self, created: Event) -> Conversation | None:
        requester = await self._find_requester(about=created)
        return None if requester is None else requester.conversation

    @override
    async def tell_requester(self, about: Event, text: str, topic: str) -> None:
        await self._tell(audience=await self._find_requester(about=about), text=text, topic=topic)

    @override
    async def tell_home(self, subscription_id: UUID, about: Event, text: str, topic: str) -> None:
        subscription = await subscriptions.find_subscription(db=self.db, subscription_id=subscription_id)
        audience = (
            await self._find_requester(about=about)
            if subscription is None
            else _home(subscription=subscription)
        )
        await self._tell(audience=audience, text=text, topic=topic)

    async def tell_subscriber(self, subscription_id: UUID, event: Event, text: str, topic: str) -> None:
        subscription = await subscriptions.find_subscription(db=self.db, subscription_id=subscription_id)

        if subscription is None:
            return

        audience = (
            self._at_origin(bot_id=subscription.bot_id, origin=event)
            if subscription.delivery is TurnDelivery.ORIGIN
            else None
        )
        await self._tell(audience=audience or _home(subscription=subscription), text=text, topic=topic)

    async def remember_home(self, subscription_id: UUID, created: Event) -> None:
        subscription = await subscriptions.find_subscription(db=self.db, subscription_id=subscription_id)

        if subscription is None or subscription.origin is SubscriptionOrigin.SYSTEM:
            return

        home = await self.find_home(created=created)

        if home is not None:
            await subscriptions.update_subscription_home(db=self.db, subscription=subscription, home=home)

    async def _tell(self, audience: Audience | None, text: str, topic: str) -> None:
        if audience is None:
            return

        await self.events.emit(
            event=BotNoticeRequested(
                key=f"{BotNoticeRequested.type}:{topic}:{audience.occasion}",
                bot_id=audience.conversation.bot_id,
                conversation=audience.conversation,
                text=audience.address(text=text),
            )
        )

    async def _find_requester(self, about: Event) -> Audience | None:
        current: Event | None = about

        while current is not None:
            if isinstance(current, BotTurnEvent) and current.delivery is TurnDelivery.ORIGIN:
                origin = await self.events.store.get_event(db=self.db, event_id=current.origin_event_id)
                return None if origin is None else self._at_origin(bot_id=current.bot_id, origin=origin)

            if isinstance(current, BotTurnRequested) and current.subscription_id is not None:
                subscription = await subscriptions.find_subscription(
                    db=self.db, subscription_id=current.subscription_id
                )

                if subscription is None or subscription.origin is not SubscriptionOrigin.SYSTEM:
                    return _home(subscription=subscription)

            current = (
                None
                if current.causation_id is None
                else await self.events.store.get_event(db=self.db, event_id=current.causation_id)
            )

        return None

    def _at_origin(self, bot_id: UUID, origin: Event) -> Audience | None:
        channel = self.catalog.observer(event_type=origin.type)

        if not isinstance(channel, ReplyChannel) or not isinstance(origin, channel.reply_origin):
            return None

        return Audience(
            conversation=Conversation(
                bot_id=bot_id,
                plugin=channel.name,
                event_type=origin.type,
                payload=PAYLOAD.validate_python(origin.model_dump(mode="json")),
            ),
            occasion=f"{bot_id}:{origin.id}",
        )


def _home(subscription: Subscription | None) -> Audience | None:
    if subscription is None or subscription.home is None:
        return None

    return Audience(
        conversation=subscription.home,
        occasion=f"{subscription.id}:{utc_now().date().isoformat()}",
        automation=subscription,
    )
