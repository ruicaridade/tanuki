import logging
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from datetime import timedelta
from pathlib import Path
from typing import ClassVar, override

import httpx2
from aiohttp import ClientSession
from fastapi import APIRouter, Request, Response, status
from fastapi.responses import JSONResponse
from slack_sdk.web.async_client import AsyncWebClient
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.dependencies import build_access, build_bot_service, build_subscriptions
from tanuki.lib.events import EventSink
from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.plugin import EventSource, Ingress, Observer, PluginTurn, TurnSource, read_body
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.secrets import SecretSeal
from tanuki.models.bot import Bot
from tanuki.plugins.slack.api import HTTP_LOGGER, SDK_LOGGER, SlackApiService, SlackFileUrlFilter
from tanuki.plugins.slack.client import create_slack_client
from tanuki.plugins.slack.errors import SlackEventError, SlackOriginMissingError
from tanuki.plugins.slack.events import (
    DIRECT_CHANNEL,
    PLUGIN_NAME,
    SlackAppCreated,
    SlackAppDeleted,
    SlackAppFailed,
    SlackAppInstalled,
    SlackAppRequested,
    SlackAppUninstalled,
    SlackAvatarPreviewRequested,
    SlackFileShared,
    SlackMessagePosted,
    SlackMessageReceived,
    SlackMessageRequested,
    SlackTypingExpired,
    SlackWorkspaceConnected,
    SlackWorkspaceRemovalRequested,
    SlackWorkspaceRemoved,
)
from tanuki.plugins.slack.router import create_router
from tanuki.plugins.slack.schema import SlackChallengeDetail, SlackEventCallback, SlackUrlVerification
from tanuki.plugins.slack.service import SlackService, slack_app_key
from tanuki.plugins.slack.tools import SlackAppTool, SlackTool
from tanuki.schema.access import TurnInitiator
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
from tanuki.tools.base import ToolContext

TIMESTAMP_HEADER = "X-Slack-Request-Timestamp"
SIGNATURE_HEADER = "X-Slack-Signature"
BODY_LIMIT = 1024 * 1024
TYPING_REFRESH = timedelta(seconds=90)
TYPING_REFRESHES = 20
FAILURE_REPLY = "Sorry, I couldn't answer that. Something went wrong on my side."
HOP_LIMIT_REACTION = "octagonal_sign"
ACCESS_REPLY = "You don't have access to {name} yet. Ask {owners} to share it with you."
ACCESS_ADMINS = "a Tanuki admin"
TURN_ENDINGS = (BotTurnCompleted.type, BotTurnSkipped.type, BotTurnFailed.type)
DOWNLOAD_TIMEOUT = 60

templates = template_environment(directory=Path(__file__).resolve().parent / "prompts")
ATTACHMENTS_TEMPLATE = templates.get_template("attachments.md.j2")


def _slack_app(event: SlackAppRequested) -> str:
    return slack_app_key(slack_app_id=event.slack_app_id)


def _answers_slack(event: BotTurnEvent) -> bool:
    return event.origin_plugin == PLUGIN_NAME and event.delivery is TurnDelivery.ORIGIN


class SlackPlugin(EventSource, TurnSource, Observer):
    name: ClassVar[str] = PLUGIN_NAME
    events: ClassVar[tuple[type[Event], ...]] = (
        SlackMessageReceived,
        SlackMessagePosted,
        SlackMessageRequested,
        SlackFileShared,
        SlackAppInstalled,
        SlackTypingExpired,
        SlackAppCreated,
        SlackAppFailed,
        SlackAppUninstalled,
        SlackAppDeleted,
        SlackWorkspaceConnected,
        SlackWorkspaceRemoved,
        SlackAppRequested,
        SlackAvatarPreviewRequested,
        SlackWorkspaceRemovalRequested,
    )
    client: AsyncWebClient | None = None
    http: httpx2.AsyncClient | None = None

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        loggers = [logging.getLogger(HTTP_LOGGER), logging.getLogger(SDK_LOGGER)]
        redaction = SlackFileUrlFilter()

        for redacted in loggers:
            redacted.addFilter(redaction)

        async with (
            ClientSession() as session,
            httpx2.AsyncClient(timeout=DOWNLOAD_TIMEOUT, follow_redirects=True) as http,
        ):
            self.client = create_slack_client(session=session)
            self.http = http

            try:
                yield
            finally:
                self.client = None
                self.http = None
                for redacted in loggers:
                    redacted.removeFilter(redaction)

    @override
    def routers(self) -> list[APIRouter]:
        return [create_router(services=self.service)]

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        slack = self.service(db=db, events=context.events)
        registry = build_bot_service(db=db, runtime=self.runtime, events=context.events)
        access = build_access(db=db, runtime=self.runtime, events=context.events)
        origin = context.origin
        unsaved = (
            await slack.save_attachments(bot=context.bot, message=origin, workspace=context.workspace)
            if isinstance(origin, SlackMessageReceived)
            else []
        )
        yield PluginTurn(
            tools=[
                SlackTool(messenger=slack),
                SlackAppTool(registry=registry, access=access, apps=slack),
            ],
            instructions=render(template=ATTACHMENTS_TEMPLATE, unsaved=unsaved) if unsaved else None,
        )

    def service(self, db: AsyncSession, events: EventSink) -> SlackService:
        settings = self.runtime.settings

        if self.client is None or self.http is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return SlackService(
            db=db,
            api=SlackApiService(client=self.client, http=self.http),
            secrets=SecretSeal(key=settings.secret_key),
            public_url=settings.public_url,
            events=events,
            store=self.runtime.event_store,
            hop_limit=settings.hop_limit,
            subscriptions=build_subscriptions(db=db, runtime=self.runtime, events=events),
        )

    @override
    async def receive(self, request: Request, db: AsyncSession) -> Ingress:
        slack = self.service(db=db, events=EventSink(db=db, store=self.runtime.event_store))
        envelope = await slack.verify_event(
            body=await read_body(request=request, limit=BODY_LIMIT),
            timestamp=request.headers.get(TIMESTAMP_HEADER),
            signature=request.headers.get(SIGNATURE_HEADER),
        )

        if isinstance(envelope, SlackUrlVerification):
            challenge = SlackChallengeDetail(challenge=envelope.challenge)
            return Ingress(response=JSONResponse(content=challenge.model_dump()), events=[])

        event = (
            await slack.read_callback(callback=envelope) if isinstance(envelope, SlackEventCallback) else None
        )
        return Ingress(
            response=Response(status_code=status.HTTP_200_OK), events=[] if event is None else [event]
        )

    @override
    async def compose_turn(self, db: AsyncSession, event: Event, bot: Bot) -> TurnInput:
        if not isinstance(event, SlackMessageReceived):
            raise SlackEventError

        slack = self.service(db=db, events=EventSink(db=db, store=self.runtime.event_store))
        return await slack.compose_turn(message=event, bot=bot)

    @override
    async def initiator(self, db: AsyncSession, event: Event) -> TurnInitiator | None:
        if not isinstance(event, SlackMessageReceived):
            return None

        slack = self.service(db=db, events=EventSink(db=db, store=self.runtime.event_store))
        return await slack.find_initiator(message=event)

    @override
    async def can_observe(self, db: AsyncSession, bot: Bot, event_filter: SubscriptionFilter) -> str | None:
        slack = self.service(db=db, events=EventSink(db=db, store=self.runtime.event_store))
        return await slack.check_observation(bot=bot, event_filter=event_filter)

    @hook(TanukiStarted, name="sync_apps")
    async def sync_apps(self, event: TanukiStarted, context: HookContext) -> None:
        await self.service(db=context.db, events=context.events).sync_apps()

    @hook(BotUpdated, name="update_apps")
    async def update_apps(self, event: BotUpdated, context: HookContext) -> None:
        await self.service(db=context.db, events=context.events).update_bot_apps(bot_id=event.bot_id)

    @hook(BotAvatarChanged, name="update_icons")
    async def update_icons(self, event: BotAvatarChanged, context: HookContext) -> None:
        slack = self.service(db=context.db, events=context.events)
        await slack.update_bot_icons(bot_id=event.bot_id, avatar=event.avatar)

    @hook(BotDeleted, name="delete_apps")
    async def delete_apps(self, event: BotDeleted, context: HookContext) -> None:
        await self.service(db=context.db, events=context.events).delete_bot_apps(bot_id=event.bot_id)

    @hook(SlackAppInstalled, name="subscribe_defaults")
    async def subscribe_defaults(self, event: SlackAppInstalled, context: HookContext) -> None:
        await self.service(db=context.db, events=context.events).subscribe_defaults(
            bot_id=event.bot_id, team_id=event.team_id, bot_user_id=event.bot_user_id
        )

    @hook(SlackAppRequested, name="create_app", external_write=True, partition=_slack_app)
    async def create_app(self, event: SlackAppRequested, context: HookContext) -> None:
        await self.service(db=context.db, events=context.events).create_requested_app(request=event)

    @hook(SlackAvatarPreviewRequested, name="post_preview", external_write=True)
    async def post_preview(self, event: SlackAvatarPreviewRequested, context: HookContext) -> None:
        await self.service(db=context.db, events=context.events).post_preview(request=event)

    @hook(SlackWorkspaceRemovalRequested, name="remove_workspace")
    async def remove_workspace(self, event: SlackWorkspaceRemovalRequested, context: HookContext) -> None:
        await self.service(db=context.db, events=context.events).remove_workspace(team_id=event.team_id)

    @hook(SlackAppUninstalled, name="forget_installation")
    async def forget_installation(self, event: SlackAppUninstalled, context: HookContext) -> None:
        await self.service(db=context.db, events=context.events).forget_installation(app_id=event.app_id)

    @hook(BotTurnRequested, name="show_typing", when=_answers_slack)
    async def show_typing(self, event: BotTurnRequested, context: HookContext) -> None:
        origin = await self._origin(event=event, context=context)

        if origin.thread_root is None:
            return

        shown = await self.service(db=context.db, events=context.events).show_typing(
            bot_id=event.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
        )

        if shown:
            await context.events.emit(
                event=SlackTypingExpired(
                    request_id=event.id,
                    bot_id=event.bot_id,
                    team_id=origin.team_id,
                    channel_id=origin.channel_id,
                    thread_ts=origin.thread_root,
                    refreshes=0,
                ),
                delay=TYPING_REFRESH,
            )

    @hook(SlackTypingExpired, name="keep_typing")
    async def keep_typing(self, event: SlackTypingExpired, context: HookContext) -> None:
        ended = await context.store.exists_caused(
            db=context.db, causation_id=event.request_id, event_types=TURN_ENDINGS
        )

        if ended or event.refreshes >= TYPING_REFRESHES:
            return

        shown = await self.service(db=context.db, events=context.events).show_typing(
            bot_id=event.bot_id, team_id=event.team_id, channel_id=event.channel_id, thread_ts=event.thread_ts
        )

        if shown:
            await context.events.emit(
                event=SlackTypingExpired(
                    request_id=event.request_id,
                    bot_id=event.bot_id,
                    team_id=event.team_id,
                    channel_id=event.channel_id,
                    thread_ts=event.thread_ts,
                    refreshes=event.refreshes + 1,
                ),
                delay=TYPING_REFRESH,
            )

    @hook(BotTurnCompleted, name="post_reply", external_write=True, when=_answers_slack)
    async def post_reply(self, event: BotTurnCompleted, context: HookContext) -> None:
        origin = await self._origin(event=event, context=context)
        slack = self.service(db=context.db, events=context.events)

        if event.silent:
            await self._clear_typing(slack=slack, event=event, origin=origin)
            return

        await slack.post_message(
            bot_id=event.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
            text=event.text,
            initiator_user_id=event.initiator_user_id,
        )

    @hook(BotTurnFailed, name="apologise", external_write=True, when=_answers_slack)
    async def apologise(self, event: BotTurnFailed, context: HookContext) -> None:
        origin = await self._origin(event=event, context=context)
        await self.service(db=context.db, events=context.events).post_message(
            bot_id=event.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
            text=FAILURE_REPLY,
            initiator_user_id=event.initiator_user_id,
        )

    @hook(
        BotTurnSkipped,
        name="mark_hop_limit",
        when=lambda event: _answers_slack(event) and event.reason is TurnSkipReason.HOP_LIMIT,
    )
    async def mark_hop_limit(self, event: BotTurnSkipped, context: HookContext) -> None:
        origin = await self._origin(event=event, context=context)
        slack = self.service(db=context.db, events=context.events)
        await self._clear_typing(slack=slack, event=event, origin=origin)
        await slack.add_reaction(
            bot_id=event.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            ts=origin.ts,
            name=HOP_LIMIT_REACTION,
        )

    @hook(
        BotTurnSkipped,
        name="refuse_access",
        external_write=True,
        when=lambda event: _answers_slack(event) and event.reason is TurnSkipReason.ACCESS_DENIED,
    )
    async def refuse_access(self, event: BotTurnSkipped, context: HookContext) -> None:
        origin = await self._origin(event=event, context=context)
        slack = self.service(db=context.db, events=context.events)
        bot = await build_bot_service(db=context.db, runtime=self.runtime, events=context.events).find_bot(
            bot_id=event.bot_id
        )

        if bot is None or origin.user_id is None:
            return

        text = ACCESS_REPLY.format(
            name=bot.display_name,
            owners=" or ".join(event.owner_emails) if event.owner_emails else ACCESS_ADMINS,
        )

        if origin.channel_type == DIRECT_CHANNEL:
            await slack.post_message(
                bot_id=event.bot_id,
                team_id=origin.team_id,
                channel_id=origin.channel_id,
                thread_ts=origin.thread_root,
                text=text,
            )
            return

        await slack.post_ephemeral(
            bot_id=event.bot_id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            user_id=origin.user_id,
            thread_ts=origin.thread_root,
            text=text,
        )

    @hook(SlackMessageRequested, name="post_requested", external_write=True)
    async def post_requested(self, event: SlackMessageRequested, context: HookContext) -> None:
        await self.service(db=context.db, events=context.events).post_message(
            bot_id=event.bot_id,
            team_id=event.team_id,
            channel_id=event.channel_id,
            thread_ts=event.thread_ts,
            text=event.text,
            initiator_user_id=event.initiator_user_id,
        )

    async def _origin(self, event: BotTurnEvent, context: HookContext) -> SlackMessageReceived:
        origin = await context.store.get_event(db=context.db, event_id=event.origin_event_id)

        if not isinstance(origin, SlackMessageReceived):
            raise SlackOriginMissingError(origin_event_id=event.origin_event_id)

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
