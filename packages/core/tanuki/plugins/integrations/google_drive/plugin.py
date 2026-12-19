import logging
import re
from collections.abc import AsyncGenerator
from contextlib import AbstractAsyncContextManager, asynccontextmanager
from datetime import timedelta
from pathlib import Path
from typing import Annotated, ClassVar, override
from uuid import UUID, uuid4

import httpx2
from fastapi import APIRouter, Depends, Query, Request, Response, status
from pydantic import ValidationError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.base import TanukiError
from tanuki.errors.connection import BotConnectionNotFoundError, ConnectionCheckError
from tanuki.errors.identity import UnauthenticatedError
from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.clock import utc_now
from tanuki.lib.dependencies import ConnectionResolverDep, EditableBot, get_admin_user
from tanuki.lib.events import EventSink
from tanuki.lib.governance import require_delivery
from tanuki.lib.hooks import HookContext, Schedule, hook
from tanuki.lib.injection import inject
from tanuki.lib.plugin import (
    ActiveConnection,
    EventSource,
    Ingress,
    Observer,
    PluginTurn,
    ResourceRule,
    SkillDirectory,
    ToolBinding,
    TurnSource,
    read_body,
)
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.secrets import SecretSeal
from tanuki.lib.state import CurrentRuntime, Database, EventSinkDep
from tanuki.lib.workflow import IntegrationAction
from tanuki.models.bot import Bot
from tanuki.models.connection import Connection
from tanuki.plugins.integrations.google_drive import queries
from tanuki.plugins.integrations.google_drive.auth import GoogleServiceAccount, GoogleTokens
from tanuki.plugins.integrations.google_drive.client import HTTP_LOGGER, GoogleQueryFilter
from tanuki.plugins.integrations.google_drive.errors import GoogleDriveNotificationError
from tanuki.plugins.integrations.google_drive.events import (
    DRIVE_CHANGES,
    POLL_TYPES,
    WORKSPACE_TYPES,
    GoogleDocCreated,
    GoogleDocRequested,
    GoogleDriveChange,
    GoogleDriveCommentAdded,
    GoogleDriveFileReference,
    GoogleDriveFileUpdated,
    GoogleDriveFileUploaded,
    GoogleDriveNotificationReceived,
    GoogleDrivePollFailed,
    GoogleDriveSyncCompleted,
    GoogleDriveSyncRequested,
)
from tanuki.plugins.integrations.google_drive.notifications import (
    GooglePush,
    GooglePushVerifier,
    notifications,
)
from tanuki.plugins.integrations.google_drive.pdf import PDF_LOGGER
from tanuki.plugins.integrations.google_drive.proto import (
    GoogleDriveReadProtocol,
    GoogleDriveWatchProtocol,
    GoogleDriveWriteProtocol,
)
from tanuki.plugins.integrations.google_drive.schema import (
    PLUGIN_NAME,
    GoogleDocCreate,
    GoogleDriveBotSettings,
    GoogleDriveCredential,
    GoogleDriveFileKind,
    GoogleDriveSearch,
    GoogleDriveSearchDetail,
    GoogleDriveSettings,
)
from tanuki.plugins.integrations.google_drive.service import GoogleDriveService
from tanuki.plugins.integrations.google_drive.tools import (
    GoogleDriveReadTool,
    GoogleDriveWatchTool,
    GoogleDriveWriteTool,
)
from tanuki.plugins.integrations.google_drive.watches import GoogleDriveWatchService
from tanuki.plugins.integrations.google_drive.workspace_events import GoogleWorkspaceClient
from tanuki.queries import connection as connections
from tanuki.schema.access import TurnInitiator
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import (
    BotConnectionAssigned,
    BotConnectionUnassigned,
    BotSubscriptionCreated,
    BotSubscriptionDeleted,
)
from tanuki.schema.events.connection import ConnectionUpdated
from tanuki.schema.events.tanuki import ScheduleFired, TanukiStarted
from tanuki.schema.subscription import SubscriptionCreate
from tanuki.schema.turn import TurnInput
from tanuki.schema.workflow import WorkflowDelivery
from tanuki.tools.base import Tool, ToolContext

SYNC = "google_drive.watches"
POLL = "google_drive.poll"
BODY_LIMIT = 1024 * 1024

PACKAGE = Path(__file__).resolve().parent
TEMPLATE = template_environment(directory=PACKAGE / "prompts").get_template("google_drive.md.j2")
READ_SCOPE = "https://www.googleapis.com/auth/drive.readonly"
WRITE_SCOPE = "https://www.googleapis.com/auth/drive"
TOKEN_SLACK = timedelta(minutes=2)

type GoogleDriveConnection = ActiveConnection[
    GoogleDriveCredential, GoogleDriveSettings, GoogleDriveBotSettings
]


async def get_drive_target(
    runtime: CurrentRuntime, events: EventSinkDep, connections: ConnectionResolverDep
) -> tuple[Bot, GoogleDriveConnection]:
    plugin = runtime.plugin_registry.plugin(kind=GoogleDrivePlugin)
    return await plugin.delivery_target(connections=connections, events=events)


DriveTargetDep = Annotated[tuple[Bot, GoogleDriveConnection], Depends(get_drive_target)]


async def get_drive(runtime: CurrentRuntime, target: DriveTargetDep) -> GoogleDriveService:
    plugin = runtime.plugin_registry.plugin(kind=GoogleDrivePlugin)
    _, connection = target
    return drive_service(plugin=plugin, connection=connection)


def drive_service(*, plugin: GoogleDrivePlugin, connection: GoogleDriveConnection) -> GoogleDriveService:
    return GoogleDriveService(
        client=plugin.client(
            identifier=connection.id, credential=connection.credential, settings=connection.settings
        ),
        drives=connection.bot_settings.drives,
        all_drives=connection.bot_settings.all_drives,
    )


DriveWriteDep = Annotated[GoogleDriveWriteProtocol, Depends(get_drive)]
CREATE_DOCUMENT = next(item for item in GoogleDriveWriteTool.permissions if item.name == "create_google_doc")


def drive_binding(
    argument: str, drive: GoogleDriveWriteProtocol, settings: GoogleDriveBotSettings
) -> ToolBinding:
    return ToolBinding(
        resource=ResourceRule(
            argument=argument,
            lookup=drive.location,
            values=None if settings.all_drives else frozenset(settings.drives),
        )
    )


async def get_watches(
    runtime: CurrentRuntime, db: Database, events: EventSinkDep
) -> GoogleDriveWatchProtocol:
    plugin = runtime.plugin_registry.plugin(kind=GoogleDrivePlugin)
    secrets = SecretSeal(key=runtime.settings.secret_key)

    def client(connection: Connection) -> GoogleWorkspaceClient:
        credential = GoogleDriveCredential.model_validate_json(secrets.open(sealed=connection.credential))
        settings = GoogleDriveSettings.model_validate(connection.settings)
        return plugin.client(identifier=connection.id, credential=credential, settings=settings)

    return GoogleDriveWatchService(db=db, events=events, client=client)


WatchesDep = Annotated[GoogleDriveWatchProtocol, Depends(get_watches)]


class GoogleDrivePlugin(
    EventSource,
    Observer,
    TurnSource,
    IntegrationAction[GoogleDriveCredential, GoogleDriveSettings, GoogleDriveBotSettings],
):
    permissions = (
        *GoogleDriveReadTool.permissions,
        *GoogleDriveWriteTool.permissions,
        *GoogleDriveWatchTool.permissions,
    )
    name: ClassVar[str] = PLUGIN_NAME
    simulation_tools = (GoogleDriveReadTool,)
    skill_directories = (SkillDirectory(path=PACKAGE / "skills", scope="connected"),)
    delivery_permission = CREATE_DOCUMENT
    delivery_receipt = GoogleDocCreated
    action_label = "Create Google Doc"
    title_label = "Document title"
    target_hint = "Paste a Google Drive folder link or ID. Each run creates a new document."
    supports_origin_delivery: ClassVar[bool] = False
    supports_external_delivery: ClassVar[bool] = True
    schedules: ClassVar[tuple[Schedule, ...]] = (
        Schedule(name=SYNC, cron="0 0 * * * *"),
        Schedule(name=POLL, cron="0 * * * * *"),
    )
    http: httpx2.AsyncClient | None = None
    verifier: GooglePushVerifier | None = None
    description: ClassVar[str] = (
        "Google Drive through a service account: search and read Docs, Sheets, Slides, Office files and "
        "PDFs with their comments and suggestions, move files to and from the bot's workspace, and "
        "optionally upload, replace, create Docs and comment"
    )
    events: ClassVar[tuple[type[Event], ...]] = (
        GoogleDocCreated,
        GoogleDocRequested,
        GoogleDriveCommentAdded,
        GoogleDriveFileUploaded,
        GoogleDriveFileUpdated,
        GoogleDriveSyncRequested,
        GoogleDriveSyncCompleted,
        GoogleDriveNotificationReceived,
        GoogleDrivePollFailed,
        *DRIVE_CHANGES.values(),
    )
    credential_model = GoogleDriveCredential
    settings_model = GoogleDriveSettings
    bot_settings_model = GoogleDriveBotSettings
    tokens: GoogleTokens | None = None

    def __init__(
        self,
        api_url: str = "https://www.googleapis.com/",
        oauth_url: str = "https://oauth2.googleapis.com/token",
        timeout: float = 30,
        transport: httpx2.AsyncBaseTransport | None = None,
    ) -> None:
        self.api_url = api_url
        self.oauth_url = oauth_url
        self.timeout = timeout
        self.transport = transport

    @override
    def routers(self) -> list[APIRouter]:
        return [folders_router]

    def dashboard_router(self) -> APIRouter:
        shared = APIRouter(prefix=f"/{self.name}")
        shared.include_router(folders_router)
        return shared

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        requests = logging.getLogger(HTTP_LOGGER)
        redaction = GoogleQueryFilter()
        requests.addFilter(redaction)
        parser = logging.getLogger(PDF_LOGGER)
        parser_level = parser.level
        parser.setLevel(logging.CRITICAL)
        self.tokens = GoogleTokens(
            token_url=self.oauth_url,
            margin=timedelta(seconds=runtime.settings.turn_timeout) + TOKEN_SLACK,
        )

        try:
            async with httpx2.AsyncClient(
                base_url=self.api_url, timeout=self.timeout, transport=self.transport
            ) as http:
                self.http = http
                self.verifier = GooglePushVerifier(http=http)
                yield
        finally:
            self.verifier = None
            self.http = None
            self.tokens = None
            requests.removeFilter(redaction)
            parser.setLevel(parser_level)

    @override
    async def check_connection(
        self, credential: GoogleDriveCredential, settings: GoogleDriveSettings
    ) -> None:
        if self.http is None:
            raise PluginRegistrationError("Google Drive has not started")
        account = GoogleServiceAccount(
            connection_id=uuid4(),
            credential=credential,
            subject=settings.subject,
            scope=READ_SCOPE if settings.read_only else WRITE_SCOPE,
        )
        client = GoogleWorkspaceClient(
            http=self.http, tokens=GoogleTokens(token_url=self.oauth_url, margin=TOKEN_SLACK), account=account
        )
        await client.list_files(query="trashed = false", drive=None, order_by=None, limit=1)

    @override
    async def prepare(
        self,
        *,
        db: AsyncSession,
        binding: BotConnectionVersion,
        settings: GoogleDriveSettings,
        bot_settings: GoogleDriveBotSettings,
        delivery: WorkflowDelivery,
    ) -> GoogleDocRequested | None:
        if settings.read_only or not (bot_settings.all_drives or bot_settings.drives):
            return None
        match = re.fullmatch(
            r"https://drive[.]google[.]com/drive/(?:u/[0-9]+/)?folders/([A-Za-z0-9_-]+)/?(?:[?#].*)?",
            delivery.target,
        )
        return GoogleDocRequested(
            binding=binding,
            source_id=delivery.source_id,
            draft=GoogleDocCreate(
                folder=match.group(1) if match else delivery.target,
                name=delivery.title,
                markdown=delivery.text,
            ),
        )

    @hook(GoogleDocRequested, name="create_document", external_write=True)
    async def create_document(
        self, event: GoogleDocRequested, context: HookContext, drive: DriveWriteDep, target: DriveTargetDep
    ) -> None:
        bot, connection = target
        arguments = event.draft.model_dump(mode="json")
        await require_delivery(
            db=context.db,
            bot_id=bot.id,
            plugin=self.name,
            permission=self.delivery_permission,
            arguments=arguments,
            binding=event.binding,
            requirements=drive_binding(argument="folder", drive=drive, settings=connection.bot_settings),
        )
        document = await drive.create_document(create=GoogleDocCreate.model_validate(arguments))
        await context.events.emit(
            event=GoogleDocCreated(
                key=f"{GoogleDocCreated.type}:{event.binding.connection_id}:{document.id}",
                bot_id=event.binding.bot_id,
                connection_id=event.binding.connection_id,
                document=GoogleDriveFileReference(id=document.id, name=document.name, url=document.url),
                folder=event.draft.folder,
                created_by=None,
                source_id=event.source_id,
            )
        )

    @asynccontextmanager
    @override
    async def integrate(
        self, db: AsyncSession, context: ToolContext, connection: GoogleDriveConnection
    ) -> AsyncGenerator[PluginTurn]:
        settings = connection.settings
        async with self.turn_service(
            provider=get_drive, target=get_drive_target, context=context, connection=connection
        ) as service:
            tools: list[Tool] = [GoogleDriveReadTool(service=service)]

            if not settings.read_only:
                tools.append(GoogleDriveWriteTool(service=service, connection_id=connection.id))

            folder = drive_binding(argument="folder", drive=service, settings=connection.bot_settings)
            file = drive_binding(argument="file", drive=service, settings=connection.bot_settings)
            turn = PluginTurn(
                bindings={
                    CREATE_DOCUMENT.name: folder,
                    "upload_google_drive_file": folder,
                    "update_google_drive_file": file,
                    "add_google_drive_comment": file,
                },
                tools=tools,
                instructions=render(
                    template=TEMPLATE,
                    subject=settings.subject,
                    client_email=connection.credential.client_email,
                    drives=connection.bot_settings.drives,
                    all_drives=connection.bot_settings.all_drives,
                    read_only=settings.read_only,
                    notifications=settings.notifications is not None,
                ),
            )

            async with self._watches(db=db) as watches:
                tools.append(GoogleDriveWatchTool(watches=watches))
                yield turn

    def client(
        self, identifier: UUID, credential: GoogleDriveCredential, settings: GoogleDriveSettings
    ) -> GoogleWorkspaceClient:
        if self.http is None or self.tokens is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        account = GoogleServiceAccount(
            connection_id=identifier,
            credential=credential,
            subject=settings.subject,
            scope=READ_SCOPE if settings.read_only else WRITE_SCOPE,
        )
        return GoogleWorkspaceClient(http=self.http, tokens=self.tokens, account=account)

    def _watches(self, db: AsyncSession) -> AbstractAsyncContextManager[GoogleDriveWatchProtocol]:
        events = EventSink(db=db, store=self.runtime.event_store)
        return inject(provider=get_watches, runtime=self.runtime, events=events)

    @override
    async def can_observe(self, db: AsyncSession, bot: Bot, draft: SubscriptionCreate) -> str | None:
        async with self._watches(db=db) as watches:
            return await watches.check(bot=bot, event_filter=draft.filter, event_type=draft.event_type)

    @override
    async def compose_turn(self, db: AsyncSession, event: Event, bot: Bot) -> TurnInput | None:
        if not isinstance(event, GoogleDriveChange):
            return None

        async with self._watches(db=db) as watches:
            return await watches.compose(bot=bot, event=event)

    @override
    async def initiator(self, db: AsyncSession, event: Event) -> TurnInitiator | None:
        return None

    @override
    async def related_event(self, events: EventSink, event: Event, bot: Bot) -> Event | None:
        if not isinstance(event, GoogleDriveChange):
            return None
        for kind in (GoogleDriveFileUploaded, GoogleDocCreated):
            key = f"{kind.type}:{event.connection_id}:{event.file_id}"
            creation = await events.store.find_event(db=events.db, key=key)
            if (
                isinstance(creation, (GoogleDriveFileUploaded, GoogleDocCreated))
                and creation.bot_id == bot.id
                and creation.source_id
            ):
                return await events.store.get_event(db=events.db, event_id=creation.source_id)
        return None

    @override
    async def receive(self, request: Request, db: AsyncSession) -> Ingress:
        if self.verifier is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        try:
            push = GooglePush.model_validate_json(await read_body(request=request, limit=BODY_LIMIT))
        except ValidationError as error:
            raise GoogleDriveNotificationError from error

        matches = await queries.list_push_connections(db=db, subscription=push.subscription)
        if len(matches) != 1:
            raise UnauthenticatedError

        connection = matches[0]
        settings = GoogleDriveSettings.model_validate(connection.settings).notifications
        if settings is None:
            raise UnauthenticatedError

        await self.verifier.verify(authorization=request.headers.get("authorization"), settings=settings)
        return Ingress(
            response=Response(status_code=status.HTTP_204_NO_CONTENT),
            events=notifications(push=push, connection_id=connection.id),
        )

    @hook(TanukiStarted, name="restore_watches")
    async def restore_watches(self, event: TanukiStarted, context: HookContext) -> None:
        await self._sync_all(context=context)
        await self._poll(context=context)

    @hook(ScheduleFired, name="renew_watches", when=lambda event: event.name == SYNC)
    async def renew_watches(self, event: ScheduleFired, context: HookContext) -> None:
        await self._sync_all(context=context)

    @hook(ScheduleFired, name="poll_files", when=lambda event: event.name == POLL)
    async def poll_files(self, event: ScheduleFired, context: HookContext) -> None:
        await self._poll(context=context)

    async def _poll(self, context: HookContext) -> None:
        for identifier in await queries.list_poll_connection_ids(
            db=context.db, event_types=POLL_TYPES, now=utc_now()
        ):
            await self._request(context=context, connection_id=identifier)

    async def _sync_all(self, context: HookContext) -> None:
        for identifier in await queries.list_connection_ids(db=context.db):
            await self._request(context=context, connection_id=identifier)

    @hook(ConnectionUpdated, name="refresh_connection", when=lambda event: event.plugin == PLUGIN_NAME)
    async def refresh_connection(self, event: ConnectionUpdated, context: HookContext) -> None:
        await self._request(context=context, connection_id=event.connection_id)

    @hook(BotConnectionAssigned, name="assign_watches", when=lambda event: event.plugin == PLUGIN_NAME)
    async def assign_watches(self, event: BotConnectionAssigned, context: HookContext) -> None:
        await self._request(context=context, connection_id=event.connection_id)
        if event.previous_connection_id is not None and event.previous_connection_id != event.connection_id:
            await self._request(context=context, connection_id=event.previous_connection_id)

    @hook(BotConnectionUnassigned, name="unassign_watches", when=lambda event: event.plugin == PLUGIN_NAME)
    async def unassign_watches(self, event: BotConnectionUnassigned, context: HookContext) -> None:
        await self._request(context=context, connection_id=event.connection_id)

    @hook(BotSubscriptionCreated, name="add_watch", when=lambda event: event.event_type in WORKSPACE_TYPES)
    async def add_watch(self, event: BotSubscriptionCreated, context: HookContext) -> None:
        await self._sync_bot(context=context, bot_id=event.bot_id)

    @hook(BotSubscriptionDeleted, name="remove_watch", when=lambda event: event.event_type in WORKSPACE_TYPES)
    async def remove_watch(self, event: BotSubscriptionDeleted, context: HookContext) -> None:
        await self._sync_bot(context=context, bot_id=event.bot_id)

    async def _sync_bot(self, context: HookContext, bot_id: UUID) -> None:
        assignment = await connections.find_bot_connection(db=context.db, bot_id=bot_id, plugin=self.name)
        if assignment is not None:
            await self._request(context=context, connection_id=assignment.connection_id)

    async def _request(self, context: HookContext, connection_id: UUID) -> None:
        await context.events.emit(
            event=GoogleDriveSyncRequested(
                connection_id=connection_id, key=f"google_drive.sync:{context.event.id}:{connection_id}"
            )
        )

    @hook(
        GoogleDriveSyncRequested, name="sync_watches", partition=lambda event: f"drive:{event.connection_id}"
    )
    async def sync_watches(
        self, event: GoogleDriveSyncRequested, context: HookContext, watches: WatchesDep
    ) -> None:
        await watches.synchronize(connection_id=event.connection_id)

    @hook(
        GoogleDriveNotificationReceived,
        name="dispatch_change",
        partition=lambda event: f"drive:{event.connection_id}:{event.file_id}",
    )
    async def dispatch_change(
        self, event: GoogleDriveNotificationReceived, context: HookContext, watches: WatchesDep
    ) -> None:
        await watches.dispatch(notification=event)


folders_router = APIRouter(dependencies=[Depends(get_admin_user)])


async def get_reader(
    db: Database, runtime: CurrentRuntime, bot: EditableBot, resolver: ConnectionResolverDep
) -> GoogleDriveReadProtocol:
    assignment = await connections.find_bot_connection(db=db, bot_id=bot.id, plugin=PLUGIN_NAME)
    if assignment is None:
        raise BotConnectionNotFoundError(bot=bot.name, plugin=PLUGIN_NAME)

    plugin = runtime.plugin_registry.plugin(kind=GoogleDrivePlugin)
    connection = await resolver.resolve_assignment(
        plugin=PLUGIN_NAME, binding=BotConnectionVersion.model_validate(assignment, from_attributes=True)
    )
    return drive_service(plugin=plugin, connection=plugin.active_connection(connection=connection))


ReaderDep = Annotated[GoogleDriveReadProtocol, Depends(get_reader)]


@folders_router.get("/bots/{name}/folders")
async def folders(
    name: str, reader: ReaderDep, search: Annotated[str, Query(max_length=200)] = ""
) -> GoogleDriveSearchDetail:
    try:
        return await reader.search(
            search=GoogleDriveSearch(kind=GoogleDriveFileKind.FOLDER, name=search.strip() or None)
        )
    except TanukiError as error:
        raise ConnectionCheckError() from error
