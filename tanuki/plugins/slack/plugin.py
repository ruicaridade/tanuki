from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from datetime import timedelta
from typing import ClassVar, override

from aiohttp import ClientSession
from fastapi import APIRouter, Request, Response, status
from fastapi.responses import JSONResponse
from slack_sdk.web.async_client import AsyncWebClient
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.clock import utc_now
from tanuki.lib.dependencies import build_bot_service, build_subscriptions
from tanuki.lib.plugin import (
    EventSource,
    Fail,
    HookContext,
    Ingress,
    Observer,
    Plugin,
    TurnSource,
    hook,
    read_body,
)
from tanuki.lib.runtime import TanukiRuntime
from tanuki.models.bot import Bot
from tanuki.plugins.slack.api import SlackApiService
from tanuki.plugins.slack.client import create_slack_client
from tanuki.plugins.slack.errors import SlackEventError
from tanuki.plugins.slack.events import (
    PLUGIN_NAME,
    SlackAppInstalled,
    SlackMessagePosted,
    SlackMessageReceived,
    SlackMessageRequested,
    SlackTypingExpired,
)
from tanuki.plugins.slack.router import create_router
from tanuki.plugins.slack.schema import SlackChallengeDetail, SlackEventCallback, SlackUrlVerification
from tanuki.plugins.slack.service import SlackService
from tanuki.plugins.slack.tools import SlackAppTool, SlackTool
from tanuki.proto.event import EventSinkProtocol
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import (
    BotAvatarChanged,
    BotDeleted,
    BotTurnCompleted,
    BotTurnEvent,
    BotTurnFailed,
    BotTurnRequested,
    BotTurnSkipped,
    BotUpdated,
    TurnDelivery,
    TurnSkipReason,
)
from tanuki.schema.events.tanuki import TanukiStarted
from tanuki.schema.subscription import SubscriptionFilter
from tanuki.schema.turn import TurnInput
from tanuki.services.avatar_renderers.resvg import ResvgAvatarRenderer
from tanuki.services.event_sinks.store import StoreEventSink
from tanuki.services.secret_seals.fernet import FernetSecretSeal
from tanuki.tools.base import Tool

TIMESTAMP_HEADER = "X-Slack-Request-Timestamp"
SIGNATURE_HEADER = "X-Slack-Signature"
BODY_LIMIT = 1024 * 1024
TYPING_REFRESH = timedelta(seconds=90)
TYPING_REFRESHES = 20
FAILURE_REPLY = "Sorry, I couldn't answer that. Something went wrong on my side."
HOP_LIMIT_REACTION = "octagonal_sign"
TURN_ENDINGS = (BotTurnCompleted.type, BotTurnSkipped.type, BotTurnFailed.type)


def _answers_slack(event: BotTurnEvent) -> bool:
    return event.origin_plugin == PLUGIN_NAME and event.delivery is TurnDelivery.ORIGIN


class SlackPlugin(Plugin, EventSource, TurnSource, Observer):
    name: ClassVar[str] = PLUGIN_NAME
    events: ClassVar[tuple[type[Event], ...]] = (
        SlackMessageReceived,
        SlackMessagePosted,
        SlackMessageRequested,
        SlackAppInstalled,
        SlackTypingExpired,
    )
    client: AsyncWebClient | None = None

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        async with ClientSession() as session:
            self.client = create_slack_client(session=session)

            try:
                yield
            finally:
                self.client = None

    @override
    def routers(self) -> list[APIRouter]:
        return [create_router(services=self.service)]

    @override
    def tools(self, db: AsyncSession, runtime: TanukiRuntime) -> list[Tool]:
        events = StoreEventSink(db=db, store=runtime.event_store)
        slack = self.service(db=db, events=events)
        return [
            SlackTool(messenger=slack),
            SlackAppTool(registry=build_bot_service(db=db, runtime=runtime, events=events), apps=slack),
        ]

    def service(self, db: AsyncSession, events: EventSinkProtocol) -> SlackService:
        settings = self.runtime.settings

        if self.client is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return SlackService(
            db=db,
            api=SlackApiService(client=self.client),
            secrets=FernetSecretSeal(key=settings.secret_key),
            public_url=settings.public_url,
            events=events,
            lookup=self.runtime.event_lookup,
            hop_limit=settings.hop_limit,
            subscriptions=build_subscriptions(db=db, runtime=self.runtime),
            renderer=ResvgAvatarRenderer(),
        )

    @override
    async def receive(self, request: Request, db: AsyncSession) -> Ingress:
        slack = self.service(db=db, events=StoreEventSink(db=db, store=self.runtime.event_store))
        envelope = await slack.verify_event(
            body=await read_body(request=request, limit=BODY_LIMIT),
            timestamp=request.headers.get(TIMESTAMP_HEADER),
            signature=request.headers.get(SIGNATURE_HEADER),
        )

        if isinstance(envelope, SlackUrlVerification):
            challenge = SlackChallengeDetail(challenge=envelope.challenge)
            return Ingress(response=JSONResponse(content=challenge.model_dump()), events=[])

        message = (
            await slack.read_message(callback=envelope) if isinstance(envelope, SlackEventCallback) else None
        )
        return Ingress(
            response=Response(status_code=status.HTTP_200_OK), events=[] if message is None else [message]
        )

    @override
    async def compose_turn(self, db: AsyncSession, event: Event, bot: Bot) -> TurnInput:
        if not isinstance(event, SlackMessageReceived):
            raise SlackEventError

        slack = self.service(db=db, events=StoreEventSink(db=db, store=self.runtime.event_store))
        return await slack.compose_turn(message=event, bot=bot)

    @override
    async def can_observe(self, db: AsyncSession, bot: Bot, event_filter: SubscriptionFilter) -> str | None:
        slack = self.service(db=db, events=StoreEventSink(db=db, store=self.runtime.event_store))
        return await slack.check_observation(bot=bot, event_filter=event_filter)

    @hook(TanukiStarted)
    async def sync_apps(self, event: TanukiStarted, context: HookContext) -> None:
        await self.service(db=context.db, events=context).sync_apps()

    @hook(BotUpdated)
    async def update_apps(self, event: BotUpdated, context: HookContext) -> None:
        await self.service(db=context.db, events=context).update_bot_apps(bot_id=event.bot_id)

    @hook(BotAvatarChanged)
    async def update_icons(self, event: BotAvatarChanged, context: HookContext) -> None:
        slack = self.service(db=context.db, events=context)
        await slack.update_bot_icons(bot_id=event.bot_id, avatar=event.avatar)

    @hook(BotDeleted)
    async def delete_apps(self, event: BotDeleted, context: HookContext) -> None:
        await self.service(db=context.db, events=context).delete_bot_apps(bot_id=event.bot_id)

    @hook(SlackAppInstalled)
    async def subscribe_defaults(self, event: SlackAppInstalled, context: HookContext) -> None:
        await self.service(db=context.db, events=context).subscribe_defaults(
            bot_id=event.bot_id, team_id=event.team_id, bot_user_id=event.bot_user_id
        )

    @hook(BotTurnRequested, when=_answers_slack, attempts=1)
    async def show_typing(self, event: BotTurnRequested, context: HookContext) -> None:
        origin = await self._origin(event=event, context=context)

        if origin.thread_root is None:
            return

        shown = await self.service(db=context.db, events=context).show_typing(
            bot_id=event.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
        )

        if shown:
            await context.emit(
                event=SlackTypingExpired(
                    request_id=event.id,
                    bot_id=event.bot_id,
                    team_id=origin.team_id,
                    channel_id=origin.channel_id,
                    thread_ts=origin.thread_root,
                    refreshes=0,
                ),
                available_at=utc_now() + TYPING_REFRESH,
            )

    @hook(SlackTypingExpired, attempts=1)
    async def keep_typing(self, event: SlackTypingExpired, context: HookContext) -> None:
        ended = await context.events.exists_caused(
            db=context.db, causation_id=event.request_id, event_types=TURN_ENDINGS
        )

        if ended or event.refreshes >= TYPING_REFRESHES:
            return

        shown = await self.service(db=context.db, events=context).show_typing(
            bot_id=event.bot_id, team_id=event.team_id, channel_id=event.channel_id, thread_ts=event.thread_ts
        )

        if shown:
            await context.emit(
                event=SlackTypingExpired(
                    request_id=event.request_id,
                    bot_id=event.bot_id,
                    team_id=event.team_id,
                    channel_id=event.channel_id,
                    thread_ts=event.thread_ts,
                    refreshes=event.refreshes + 1,
                ),
                available_at=utc_now() + TYPING_REFRESH,
            )

    @hook(BotTurnCompleted, when=_answers_slack)
    async def post_reply(self, event: BotTurnCompleted, context: HookContext) -> None:
        origin = await self._origin(event=event, context=context)
        slack = self.service(db=context.db, events=context)

        if event.silent:
            await self._clear_typing(slack=slack, event=event, origin=origin)
            return

        await slack.post_message(
            bot_id=event.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
            text=event.text,
        )

    @hook(BotTurnFailed, when=_answers_slack)
    async def apologise(self, event: BotTurnFailed, context: HookContext) -> None:
        origin = await self._origin(event=event, context=context)
        await self.service(db=context.db, events=context).post_message(
            bot_id=event.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
            text=FAILURE_REPLY,
        )

    @hook(
        BotTurnSkipped,
        when=lambda event: _answers_slack(event) and event.reason is TurnSkipReason.HOP_LIMIT,
        attempts=1,
    )
    async def mark_hop_limit(self, event: BotTurnSkipped, context: HookContext) -> None:
        origin = await self._origin(event=event, context=context)
        slack = self.service(db=context.db, events=context)
        await self._clear_typing(slack=slack, event=event, origin=origin)
        await slack.add_reaction(
            bot_id=event.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            ts=origin.ts,
            name=HOP_LIMIT_REACTION,
        )

    @hook(SlackMessageRequested)
    async def post_requested(self, event: SlackMessageRequested, context: HookContext) -> None:
        await self.service(db=context.db, events=context).post_message(
            bot_id=event.bot_id,
            team_id=event.team_id,
            channel_id=event.channel_id,
            thread_ts=event.thread_ts,
            text=event.text,
        )

    async def _origin(self, event: BotTurnEvent, context: HookContext) -> SlackMessageReceived:
        origin = await context.events.get_event(db=context.db, event_id=event.origin_event_id)

        if not isinstance(origin, SlackMessageReceived):
            raise Fail(reason="the Slack message that started this turn is gone")

        return origin

    async def _clear_typing(
        self, slack: SlackService, event: BotTurnEvent, origin: SlackMessageReceived
    ) -> None:
        if origin.thread_root is not None:
            await slack.clear_typing(
                bot_id=event.bot_id,
                team_id=origin.team_id,
                channel_id=origin.channel_id,
                thread_ts=origin.thread_root,
            )
