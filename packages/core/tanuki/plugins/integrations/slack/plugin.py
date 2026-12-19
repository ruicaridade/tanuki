import logging
import re
from collections.abc import AsyncGenerator
from contextlib import AbstractAsyncContextManager, asynccontextmanager
from datetime import timedelta
from pathlib import Path
from typing import Annotated, ClassVar, override

import httpx2
from aiohttp import ClientSession
from fastapi import APIRouter, Depends, Request, Response, status
from fastapi.responses import JSONResponse
from pydantic import ValidationError
from slack_sdk.web.async_client import AsyncWebClient
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.dependencies import (
    AccessDep,
    BotRegistryDep,
    Database,
    EventSinkDep,
    SubscriptionDep,
    TurnHistoryDep,
    get_admin_user,
)
from tanuki.lib.events import EventSink
from tanuki.lib.governance import authorize
from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.injection import inject
from tanuki.lib.plugin import (
    EventSource,
    Ingress,
    Observer,
    PluginTurn,
    SubscriptionRule,
    ToolBinding,
    TurnSource,
    WorkflowDestination,
    read_body,
)
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.secrets import SecretSeal
from tanuki.lib.state import CurrentRuntime
from tanuki.models.bot import Bot
from tanuki.plugins.integrations.slack import queries as slack_queries
from tanuki.plugins.integrations.slack.api import HTTP_LOGGER, SDK_LOGGER, SlackApiService, SlackFileUrlFilter
from tanuki.plugins.integrations.slack.client import create_slack_client
from tanuki.plugins.integrations.slack.errors import (
    SlackEventError,
    SlackOriginMissingError,
)
from tanuki.plugins.integrations.slack.events import (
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
    SlackReactionChanged,
    SlackTypingExpired,
    SlackWorkspaceConnected,
    SlackWorkspaceRemovalRequested,
    SlackWorkspaceRemoved,
)
from tanuki.plugins.integrations.slack.proto import (
    SlackAppProtocol,
    SlackAppSyncProtocol,
    SlackIntakeProtocol,
    SlackMessengerProtocol,
    SlackWorkspaceProtocol,
)
from tanuki.plugins.integrations.slack.router import create_router, management_router
from tanuki.plugins.integrations.slack.schema import (
    USABLE_APP_STATUSES,
    SlackChallengeDetail,
    SlackEventCallback,
    SlackMessageCreate,
    SlackUrlVerification,
)
from tanuki.plugins.integrations.slack.service import SlackService, slack_app_key
from tanuki.plugins.integrations.slack.tools import SlackAppTool, SlackTool
from tanuki.schema.access import TurnInitiator
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import (
    TURN_OUTCOMES,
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
from tanuki.schema.permission import ArgumentRule, Decision
from tanuki.schema.subscription import SubscriptionCreate
from tanuki.schema.turn import TurnInput
from tanuki.tools.base import Tool, ToolContext

TIMESTAMP_HEADER = "X-Slack-Request-Timestamp"
SIGNATURE_HEADER = "X-Slack-Signature"
BODY_LIMIT = 1024 * 1024
TYPING_REFRESH = timedelta(seconds=90)
TYPING_REFRESHES = 20
FAILURE_REPLY = "Sorry, I couldn't answer that. Something went wrong on my side."
HOP_LIMIT_REACTION = "octagonal_sign"
ACCESS_REPLY = "You don't have access to {name} yet. Ask {owners} to share it with you."
ACCESS_ADMINS = "a Tanuki admin"
DOWNLOAD_TIMEOUT = 60

templates = template_environment(directory=Path(__file__).resolve().parent / "prompts")
ATTACHMENTS_TEMPLATE = templates.get_template("attachments.md.j2")


def _slack_app(event: SlackAppRequested) -> str:
    return slack_app_key(slack_app_id=event.slack_app_id)


def _answers_slack(event: BotTurnEvent) -> bool:
    return event.origin_plugin == PLUGIN_NAME and event.delivery is TurnDelivery.ORIGIN


async def get_slack(
    runtime: CurrentRuntime,
    db: Database,
    events: EventSinkDep,
    subscriptions: SubscriptionDep,
    history: TurnHistoryDep,
) -> SlackService:
    plugin = runtime.plugin_registry.plugin(kind=SlackPlugin)
    settings = runtime.settings

    if plugin.client is None or plugin.http is None:
        raise PluginRegistrationError(f"plugin {plugin.name!r} hasn't started")

    return SlackService(
        db=db,
        api=SlackApiService(client=plugin.client, http=plugin.http),
        secrets=SecretSeal(key=settings.secret_key),
        public_url=settings.public_url,
        events=events,
        store=runtime.event_store,
        hop_limit=settings.hop_limit,
        subscriptions=subscriptions,
        history=history,
    )


SlackSyncDep = Annotated[SlackAppSyncProtocol, Depends(get_slack)]
SlackMessengerDep = Annotated[SlackMessengerProtocol, Depends(get_slack)]
SlackWorkspaceDep = Annotated[SlackWorkspaceProtocol, Depends(get_slack)]


async def get_turn_tools(
    intake: Annotated[SlackIntakeProtocol, Depends(get_slack)],
    messenger: SlackMessengerDep,
    apps: Annotated[SlackAppProtocol, Depends(get_slack)],
    bots: BotRegistryDep,
    access: AccessDep,
) -> tuple[SlackIntakeProtocol, list[Tool]]:
    return intake, [SlackTool(messenger=messenger), SlackAppTool(registry=bots, access=access, apps=apps)]


MESSAGE = next(item for item in SlackTool.permissions if item.name == "send_slack_message")


async def message_binding(db: AsyncSession, bot: Bot) -> ToolBinding:
    apps = await slack_queries.list_bot_slack_apps(db=db, bot_id=bot.id)
    teams = frozenset(app.workspace.team_id for app in apps if app.status in USABLE_APP_STATUSES)
    return ToolBinding(
        input_model=SlackMessageCreate,
        constraints=(ArgumentRule(argument="team_id", values=teams),),
        subscription=SubscriptionRule(
            event_type=SlackMessageReceived.type, group="team_id", target="channel_id"
        ),
    )


class SlackPlugin(EventSource, TurnSource, Observer, WorkflowDestination):
    permissions = (
        *SlackAppTool.permissions,
        *SlackTool.permissions,
    )
    delivery_receipt = SlackMessagePosted
    reply_receipt = SlackMessagePosted
    target_hint: ClassVar[str] = (
        "Paste an app.slack.com/client link or T…/C… with an optional /thread timestamp. "
        "A matching source thread in this channel is reused."
    )

    @override
    async def plan_delivery(
        self, events: EventSink, bot: Bot, target: str, text: str, source: Event | None
    ) -> SlackMessageRequested | None:
        match = re.fullmatch(
            r"(?:https://app[.]slack[.]com/client/)?([TE][A-Z0-9]+)/([CG][A-Z0-9]+)(?:/([0-9]+[.][0-9]+))?/?",
            target,
        )
        if not match:
            return None
        team, channel, thread = match.groups()
        if (
            not thread
            and isinstance(source, SlackMessageReceived)
            and source.team_id == team
            and source.channel_id == channel
        ):
            thread = source.thread_root
        try:
            draft = SlackMessageCreate(team_id=team, channel_id=channel, thread_ts=thread, text=text)
        except ValidationError:
            return None
        decision = await authorize(
            db=events.db,
            bot_id=bot.id,
            plugin=self.name,
            permission=MESSAGE,
            binding=None,
            arguments=draft.model_dump(mode="json"),
            requirements=await message_binding(db=events.db, bot=bot),
            origin=None,
        )
        if decision != Decision.ALLOW:
            return None
        return SlackMessageRequested(bot_id=bot.id, **draft.model_dump())

    name: ClassVar[str] = PLUGIN_NAME
    events: ClassVar[tuple[type[Event], ...]] = (
        SlackMessageReceived,
        SlackMessagePosted,
        SlackMessageRequested,
        SlackReactionChanged,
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
        return [create_router(services=get_slack)]

    def dashboard_router(self) -> APIRouter:
        shared = APIRouter(prefix=f"/{self.name}", dependencies=[Depends(get_admin_user)])
        shared.include_router(management_router(services=get_slack))
        return shared

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        async with inject(provider=get_turn_tools, runtime=self.runtime, events=context.events) as (
            slack,
            tools,
        ):
            origin = context.origin
            unsaved = (
                await slack.save_attachments(bot=context.bot, message=origin, workspace=context.workspace)
                if isinstance(origin, SlackMessageReceived)
                else []
            )
            yield PluginTurn(
                bindings={MESSAGE.name: await message_binding(db=db, bot=context.bot)},
                tools=tools,
                instructions=render(template=ATTACHMENTS_TEMPLATE, unsaved=unsaved) if unsaved else None,
            )

    def _intake(self, db: AsyncSession) -> AbstractAsyncContextManager[SlackIntakeProtocol]:
        events = EventSink(db=db, store=self.runtime.event_store)
        return inject(provider=get_slack, runtime=self.runtime, events=events)

    @override
    async def receive(self, request: Request, db: AsyncSession) -> Ingress:
        async with self._intake(db=db) as slack:
            envelope = await slack.verify_event(
                body=await read_body(request=request, limit=BODY_LIMIT),
                timestamp=request.headers.get(TIMESTAMP_HEADER),
                signature=request.headers.get(SIGNATURE_HEADER),
            )

            if isinstance(envelope, SlackUrlVerification):
                challenge = SlackChallengeDetail(challenge=envelope.challenge)
                return Ingress(response=JSONResponse(content=challenge.model_dump()), events=[])

            event = (
                await slack.read_callback(callback=envelope)
                if isinstance(envelope, SlackEventCallback)
                else None
            )
            return Ingress(
                response=Response(status_code=status.HTTP_200_OK), events=[] if event is None else [event]
            )

    @override
    async def compose_turn(self, db: AsyncSession, event: Event, bot: Bot) -> TurnInput:
        if not isinstance(event, SlackMessageReceived):
            raise SlackEventError

        async with self._intake(db=db) as slack:
            return await slack.compose_turn(message=event, bot=bot)

    @override
    async def initiator(self, db: AsyncSession, event: Event) -> TurnInitiator | None:
        if not isinstance(event, SlackMessageReceived):
            return None

        async with self._intake(db=db) as slack:
            return await slack.find_initiator(message=event)

    @override
    async def can_observe(self, db: AsyncSession, bot: Bot, draft: SubscriptionCreate) -> str | None:
        async with self._intake(db=db) as slack:
            return await slack.check_observation(bot=bot, event_filter=draft.filter)

    @hook(TanukiStarted, name="sync_apps")
    async def sync_apps(self, event: TanukiStarted, context: HookContext, slack: SlackSyncDep) -> None:
        await slack.sync_apps()

    @hook(BotUpdated, name="update_apps")
    async def update_apps(self, event: BotUpdated, context: HookContext, slack: SlackSyncDep) -> None:
        await slack.update_bot_apps(bot_id=event.bot_id)

    @hook(BotAvatarChanged, name="update_icons")
    async def update_icons(self, event: BotAvatarChanged, context: HookContext, slack: SlackSyncDep) -> None:
        await slack.update_bot_icons(bot_id=event.bot_id, avatar=event.avatar)

    @hook(BotDeleted, name="delete_apps")
    async def delete_apps(self, event: BotDeleted, context: HookContext, slack: SlackSyncDep) -> None:
        await slack.delete_bot_apps(bot_id=event.bot_id)

    @hook(SlackAppInstalled, name="subscribe_defaults")
    async def subscribe_defaults(
        self, event: SlackAppInstalled, context: HookContext, slack: SlackSyncDep
    ) -> None:
        await slack.subscribe_defaults(
            bot_id=event.bot_id, team_id=event.team_id, bot_user_id=event.bot_user_id
        )

    @hook(SlackAppRequested, name="create_app", external_write=True, partition=_slack_app)
    async def create_app(self, event: SlackAppRequested, context: HookContext, slack: SlackSyncDep) -> None:
        await slack.create_requested_app(request=event)

    @hook(SlackAvatarPreviewRequested, name="post_preview", external_write=True)
    async def post_preview(
        self, event: SlackAvatarPreviewRequested, context: HookContext, slack: SlackSyncDep
    ) -> None:
        await slack.post_preview(request=event)

    @hook(SlackWorkspaceRemovalRequested, name="remove_workspace")
    async def remove_workspace(
        self, event: SlackWorkspaceRemovalRequested, context: HookContext, slack: SlackWorkspaceDep
    ) -> None:
        await slack.remove_workspace(team_id=event.team_id)

    @hook(SlackAppUninstalled, name="forget_installation")
    async def forget_installation(
        self, event: SlackAppUninstalled, context: HookContext, slack: SlackSyncDep
    ) -> None:
        await slack.forget_installation(app_id=event.app_id)

    @hook(BotTurnRequested, name="show_typing", when=_answers_slack)
    async def show_typing(
        self, event: BotTurnRequested, context: HookContext, slack: SlackMessengerDep
    ) -> None:
        origin = await self._origin(event=event, context=context)

        if origin.thread_root is None:
            return

        shown = await slack.show_typing(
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
    async def keep_typing(
        self, event: SlackTypingExpired, context: HookContext, slack: SlackMessengerDep
    ) -> None:
        ended = await context.store.exists_caused(
            db=context.db, causation_id=event.request_id, event_types=TURN_OUTCOMES
        )

        if ended or event.refreshes >= TYPING_REFRESHES:
            return

        shown = await slack.show_typing(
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
    async def post_reply(
        self, event: BotTurnCompleted, context: HookContext, slack: SlackMessengerDep
    ) -> None:
        origin = await self._origin(event=event, context=context)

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
            reply_to_request_id=event.causation_id,
        )

    @hook(BotTurnFailed, name="apologise", external_write=True, when=_answers_slack)
    async def apologise(self, event: BotTurnFailed, context: HookContext, slack: SlackMessengerDep) -> None:
        origin = await self._origin(event=event, context=context)
        await slack.post_message(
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
    async def mark_hop_limit(
        self, event: BotTurnSkipped, context: HookContext, slack: SlackMessengerDep
    ) -> None:
        origin = await self._origin(event=event, context=context)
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
    async def refuse_access(
        self, event: BotTurnSkipped, context: HookContext, slack: SlackMessengerDep, bots: BotRegistryDep
    ) -> None:
        origin = await self._origin(event=event, context=context)
        bot = await bots.find_bot(bot_id=event.bot_id)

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
    async def post_requested(
        self, event: SlackMessageRequested, context: HookContext, slack: SlackMessengerDep
    ) -> None:
        await slack.post_message(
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
        self, slack: SlackMessengerProtocol, event: BotTurnEvent, origin: SlackMessageReceived
    ) -> None:
        if origin.thread_root is not None:
            await slack.clear_typing(
                bot_id=event.bot_id,
                team_id=origin.team_id,
                channel_id=origin.channel_id,
                thread_ts=origin.thread_root,
            )
