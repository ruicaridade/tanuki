import hashlib
import logging
import re
from datetime import UTC, datetime, timedelta
from pathlib import Path, PurePosixPath
from typing import override
from urllib.parse import urlencode
from uuid import UUID

import anyio
from pydantic import AnyHttpUrl, ValidationError
from slack_sdk.signature import SignatureVerifier
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.secret import SecretUnreadableError
from tanuki.lib.avatars import avatar_digest, render_avatar
from tanuki.lib.clock import utc_now
from tanuki.lib.events import EventSink, EventStore
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.secrets import SecretSeal
from tanuki.models.bot import Bot
from tanuki.plugins.integrations.slack import queries as slack
from tanuki.plugins.integrations.slack.errors import (
    SlackApiCallError,
    SlackAppMissingError,
    SlackEventError,
    SlackFileError,
    SlackGrantError,
    SlackInstallError,
    SlackNotConfiguredError,
    SlackSignatureError,
    SlackTargetError,
    SlackTeamRequiredError,
    SlackUploadUnconfirmedError,
    SlackWorkspaceNotFoundError,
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
    SlackAttachment,
    SlackAvatarPreviewRequested,
    SlackFileShared,
    SlackMessagePosted,
    SlackMessageReceived,
    SlackMessageRequested,
    SlackReactionChanged,
    SlackReply,
    SlackUninstallReason,
    SlackWorkspaceConnected,
    SlackWorkspaceRemovalRequested,
    SlackWorkspaceRemoved,
    member_identity,
    mentioned_users,
    message_key,
)
from tanuki.plugins.integrations.slack.files import (
    FILE_LIMIT,
    describe_size,
    download_url,
    read_attachments,
    read_file,
    safe_name,
    skip_reason,
    write_file,
)
from tanuki.plugins.integrations.slack.models import SlackApp, SlackWorkspace
from tanuki.plugins.integrations.slack.proto import (
    SlackApiProtocol,
    SlackAppSyncProtocol,
    SlackIntakeProtocol,
    SlackManagementProtocol,
    SlackMessengerProtocol,
)
from tanuki.plugins.integrations.slack.schema import (
    INSTALLABLE_APP_STATUSES,
    SLACK_ENVELOPE,
    USABLE_APP_STATUSES,
    SlackAppDetail,
    SlackAppStatus,
    SlackEnvelope,
    SlackEventCallback,
    SlackFileCreate,
    SlackFileSharedDetail,
    SlackManifest,
    SlackManifestAppHome,
    SlackManifestBotUser,
    SlackManifestDisplay,
    SlackManifestEvents,
    SlackManifestFeatures,
    SlackManifestOauth,
    SlackManifestScopes,
    SlackManifestSettings,
    SlackMessageCreate,
    SlackThreadExcerpt,
    SlackTokenRotation,
    SlackUnsavedFile,
    SlackUrlVerification,
    SlackWorkspaceCreate,
)
from tanuki.proto import SubscriptionManageProtocol, TurnHistoryProtocol, WorkspaceFiles
from tanuki.queries import bot as bots
from tanuki.queries import subscription as subscriptions
from tanuki.queries import user as users
from tanuki.schema.access import TurnInitiator
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.events.base import Event
from tanuki.schema.identity import VerifiedIdentity
from tanuki.schema.subscription import (
    SubscriptionCondition,
    SubscriptionCreate,
    SubscriptionFilter,
    SubscriptionOperator,
    SubscriptionOrigin,
)
from tanuki.schema.turn import TurnInput

EVENTS_PATH = "/events/slack"
CALLBACK_PATH = "/plugins/slack/oauth/callback"
AUTHORIZE_URL = "https://slack.com/oauth/v2/authorize"
APP_REDIRECT_URL = "https://slack.com/app_redirect"
INSTALL_LINK_LIFETIME = timedelta(minutes=30)
CONFIG_TOKEN_MARGIN = timedelta(minutes=5)
SIGNATURE_TIMESTAMP = re.compile(r"[0-9]{1,12}")
SIGNATURE_FORMAT = re.compile(r"v0=[0-9a-f]{64}")
APP_NAME_LIMIT = 35
APP_DESCRIPTION_LIMIT = 140
BOT_SCOPES = (
    "app_mentions:read",
    "channels:history",
    "chat:write",
    "files:read",
    "files:write",
    "groups:history",
    "im:history",
    "mpim:history",
    "reactions:read",
    "reactions:write",
    "users:read",
    "users:read.email",
)
BOT_EVENTS = (
    "app_mention",
    "message.channels",
    "message.groups",
    "message.im",
    "message.mpim",
    "reaction_added",
    "reaction_removed",
    SlackUninstallReason.APP_UNINSTALLED,
    SlackUninstallReason.TOKENS_REVOKED,
)
MESSAGE_EVENT = "message"
APP_READY_REPLY = (
    "{name}'s Slack app is ready. A Slack admin needs to open this link within 30 minutes "
    "to install it: {url}"
)
APP_INSTALLED_REPLY = "{name}'s Slack app is already installed."
APP_OUTDATED_REPLY = (
    "{name}'s Slack app works, but it needs reinstalling to grant new permissions. "
    "A Slack admin needs to open this link within 30 minutes: {url}"
)
APP_FAILED_REPLY = "I couldn't create {name}'s Slack app: {reason}"
MESSAGE_SUBTYPES = (None, "thread_broadcast", "file_share")
TYPING_STATUS = "is typing..."
THREAD_LIMIT = 30
TEAM_FIELD = "team_id"
CHANNEL_FIELD = "channel_id"
SUBSCRIPTION_CREATOR = "slack"
ATTACHMENT_TIMEOUT = 120
UPLOAD_TIMEOUT = 120
NO_WORKSPACE = "you have no workspace to save files in"
HIDDEN_FILE = "Slack wouldn't share the file's details"
NO_LINK = "Slack didn't include a download link"
DOWNLOAD_FAILED = "Slack wouldn't hand the file over"
WRITE_FAILED = "it couldn't be written to your workspace"
TOO_SLOW = "saving it took too long"
ICON_SIZE = 1024
PREVIEW_SIZE = 512
PREVIEW_FILENAME = "avatar.png"

templates = template_environment(directory=Path(__file__).resolve().parent / "prompts")
CONTEXT_TEMPLATE = templates.get_template("context.md.j2")
MESSAGE_TEMPLATE = templates.get_template("message.md.j2")

logger = logging.getLogger(__name__)


class SlackService(
    SlackManagementProtocol,
    SlackAppSyncProtocol,
    SlackIntakeProtocol,
    SlackMessengerProtocol,
):
    def __init__(
        self,
        *,
        db: AsyncSession,
        api: SlackApiProtocol,
        secrets: SecretSeal,
        public_url: AnyHttpUrl | None,
        events: EventSink,
        store: EventStore,
        hop_limit: int,
        subscriptions: SubscriptionManageProtocol,
        history: TurnHistoryProtocol,
    ) -> None:
        self.db = db
        self.api = api
        self.secrets = secrets
        self.public_url = public_url
        self.events = events
        self.store = store
        self.hop_limit = hop_limit
        self.subscriptions = subscriptions
        self.history = history

    @override
    async def grant_workspace(self, grant: SlackWorkspaceCreate) -> SlackWorkspace:
        self._require_configured()

        try:
            rotation = await self.api.rotate_token(refresh_token=grant.refresh_token)
        except SlackApiCallError as error:
            raise SlackGrantError(reason=error.reason) from error

        if await slack.exists_slack_workspace(db=self.db, team_id=rotation.team_id):
            workspace = await slack.get_slack_workspace(db=self.db, team_id=rotation.team_id)
            return await self._store_rotation(workspace=workspace, rotation=rotation)

        workspace = await slack.create_slack_workspace(
            db=self.db,
            team_id=rotation.team_id,
            user_id=rotation.user_id,
            refresh_token_sealed=self.secrets.seal(value=rotation.refresh_token),
            access_token_sealed=self.secrets.seal(value=rotation.token),
            access_expires_at=datetime.fromtimestamp(rotation.exp, tz=UTC),
        )
        await self.events.emit(
            event=SlackWorkspaceConnected(team_id=workspace.team_id, user_id=workspace.user_id)
        )
        return workspace

    @override
    async def list_workspaces(self) -> list[SlackWorkspace]:
        return list(await slack.list_slack_workspaces(db=self.db))

    @override
    async def get_workspace(self, team_id: str) -> SlackWorkspace:
        if not await slack.exists_slack_workspace(db=self.db, team_id=team_id):
            raise SlackWorkspaceNotFoundError(team_id=team_id)

        return await slack.get_slack_workspace(db=self.db, team_id=team_id)

    @override
    async def request_removal(self, team_id: str) -> None:
        workspace = await self.get_workspace(team_id=team_id)
        await self.events.emit(event=SlackWorkspaceRemovalRequested(team_id=workspace.team_id))

    @override
    async def remove_workspace(self, team_id: str) -> None:
        if not await slack.exists_slack_workspace(db=self.db, team_id=team_id):
            return

        workspace = await slack.get_slack_workspace(db=self.db, team_id=team_id)

        for slack_app in await slack.list_workspace_slack_apps(db=self.db, workspace=workspace):
            await self._delete_app(slack_app=slack_app)

        await slack.delete_slack_workspace(db=self.db, workspace=workspace)
        await self.events.emit(event=SlackWorkspaceRemoved(team_id=team_id))

    @override
    async def list_apps(self, bot: Bot) -> list[SlackAppDetail]:
        return [
            self._describe(slack_app=slack_app)
            for slack_app in await slack.list_bot_slack_apps(db=self.db, bot_id=bot.id)
        ]

    @override
    async def connect_app(self, bot: Bot, team_id: str, reply: SlackReply | None) -> SlackAppDetail:
        self._require_configured()
        workspace = await self.get_workspace(team_id=team_id)

        if await slack.exists_bot_slack_app(db=self.db, bot_id=bot.id, team_id=team_id):
            slack_app = await slack.get_bot_slack_app(db=self.db, bot_id=bot.id, team_id=team_id)
        else:
            slack_app = await slack.create_slack_app(db=self.db, bot_id=bot.id, workspace=workspace)

        if slack_app.app_id is None:
            await slack.update_slack_app_pending(db=self.db, slack_app=slack_app)
            await self.events.emit(
                event=SlackAppRequested(
                    bot_id=bot.id, team_id=team_id, slack_app_id=slack_app.id, reply=reply
                ),
            )

        return self._describe(slack_app=slack_app)

    @override
    async def create_requested_app(self, request: SlackAppRequested) -> None:
        if not await slack.exists_slack_app(db=self.db, slack_app_id=request.slack_app_id):
            return

        if not await bots.exists_bot_id(db=self.db, bot_id=request.bot_id):
            return

        slack_app = await slack.get_slack_app(db=self.db, slack_app_id=request.slack_app_id)
        bot = await bots.get_bot_by_id(db=self.db, bot_id=request.bot_id)

        if slack_app.app_id is None:
            await self._create_app(slack_app=slack_app, bot=bot)

        text = self._app_outcome(slack_app=slack_app, bot=bot)

        if request.reply is None or text is None:
            return

        await self.events.emit(
            event=SlackMessageRequested(
                bot_id=request.reply.bot_id,
                team_id=request.reply.team_id,
                channel_id=request.reply.channel_id,
                thread_ts=request.reply.thread_ts,
                text=text,
                initiator_user_id=request.reply.initiator_user_id,
            ),
        )

    @override
    async def choose_team(self, team_id: str | None, origin: Event | None) -> str:
        if team_id is not None:
            return team_id

        if isinstance(origin, SlackMessageReceived):
            return origin.team_id

        workspaces = await self.list_workspaces()

        if len(workspaces) != 1:
            raise SlackTeamRequiredError(workspaces=len(workspaces))

        return workspaces[0].team_id

    @override
    async def plan_preview(
        self, bot: Bot, avatar: BotAvatar, title: str, origin: Event | None
    ) -> SlackAvatarPreviewRequested:
        if not isinstance(origin, SlackMessageReceived):
            raise SlackTargetError(reason="avatar previews can only be shown in a Slack conversation")

        await self._require_app(bot_id=bot.id, team_id=origin.team_id)

        return SlackAvatarPreviewRequested(
            bot_id=bot.id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
            title=title,
            avatar=avatar,
        )

    @override
    async def post_preview(self, request: SlackAvatarPreviewRequested) -> None:
        if not await slack.exists_bot_slack_app(db=self.db, bot_id=request.bot_id, team_id=request.team_id):
            return

        slack_app = await slack.get_bot_slack_app(db=self.db, bot_id=request.bot_id, team_id=request.team_id)
        image = await render_avatar(avatar=request.avatar, size=PREVIEW_SIZE)

        try:
            await self.api.upload_file(
                token=self._bot_token(slack_app=slack_app),
                channel=request.channel_id,
                thread_ts=request.thread_ts,
                content=image,
                filename=PREVIEW_FILENAME,
                title=request.title,
                alt_text=request.title,
            )
        except SlackApiCallError as error:
            logger.warning(
                "slack avatar preview failed", extra={"app_id": slack_app.app_id, "reason": error.reason}
            )

    @override
    async def install_app(self, state: str, code: str | None, error: str | None) -> str:
        if error is not None or code is None:
            raise SlackInstallError(reason="Slack didn't install the app")

        slack_app_id = self._read_state(state=state)

        if not await slack.exists_slack_app(db=self.db, slack_app_id=slack_app_id):
            raise SlackInstallError(reason="the bot's Slack app no longer exists")

        slack_app = await slack.get_slack_app(db=self.db, slack_app_id=slack_app_id)

        if slack_app.client_id is None or slack_app.client_secret_sealed is None:
            raise SlackInstallError(reason="the bot's Slack app hasn't been created")

        try:
            installation = await self.api.exchange_code(
                client_id=slack_app.client_id,
                client_secret=self.secrets.open(sealed=slack_app.client_secret_sealed),
                code=code,
                redirect_uri=self._url(path=CALLBACK_PATH),
            )
        except SlackApiCallError as failure:
            raise SlackInstallError(reason=f"Slack refused the install: {failure.reason}") from failure

        if installation.app_id != slack_app.app_id or installation.team.id != slack_app.workspace.team_id:
            raise SlackInstallError(reason="Slack installed a different app or workspace")

        await slack.update_slack_app_installation(
            db=self.db,
            slack_app=slack_app,
            bot_token_sealed=self.secrets.seal(value=installation.access_token),
            bot_user_id=installation.bot_user_id,
        )
        await self.events.emit(
            event=SlackAppInstalled(
                bot_id=slack_app.bot_id, team_id=installation.team.id, bot_user_id=installation.bot_user_id
            ),
        )
        return _messages_url(app_id=installation.app_id, team_id=installation.team.id)

    @override
    async def sync_apps(self) -> None:
        for slack_app in await slack.list_slack_apps(db=self.db):
            if not await bots.exists_bot_id(db=self.db, bot_id=slack_app.bot_id):
                await self._delete_app(slack_app=slack_app)
                continue

            bot = await bots.get_bot_by_id(db=self.db, bot_id=slack_app.bot_id)
            await self._update_app(slack_app=slack_app, bot=bot)
            await self._set_icon(slack_app=slack_app, avatar=bot.avatar)

            if slack_app.bot_user_id is not None and slack_app.bot_token_sealed is not None:
                await self.subscribe_defaults(
                    bot_id=slack_app.bot_id,
                    team_id=slack_app.workspace.team_id,
                    bot_user_id=slack_app.bot_user_id,
                )

    @override
    async def subscribe_defaults(self, bot_id: UUID, team_id: str, bot_user_id: str) -> None:
        if not await bots.exists_bot_id(db=self.db, bot_id=bot_id):
            return

        bot = await bots.get_bot_by_id(db=self.db, bot_id=bot_id)

        for draft in self.default_subscriptions(team_id=team_id, bot_user_id=bot_user_id):
            await self.subscriptions.ensure_subscription(
                bot=bot,
                draft=draft,
                created_by=SUBSCRIPTION_CREATOR,
                created_by_user_id=None,
                origin=SubscriptionOrigin.SYSTEM,
            )

    @override
    async def update_bot_apps(self, bot_id: UUID) -> None:
        if not await bots.exists_bot_id(db=self.db, bot_id=bot_id):
            return

        bot = await bots.get_bot_by_id(db=self.db, bot_id=bot_id)

        for slack_app in await slack.list_bot_slack_apps(db=self.db, bot_id=bot_id):
            await self._update_app(slack_app=slack_app, bot=bot)

    @override
    async def update_bot_icons(self, bot_id: UUID, avatar: BotAvatar) -> None:
        for slack_app in await slack.list_bot_slack_apps(db=self.db, bot_id=bot_id):
            await self._set_icon(slack_app=slack_app, avatar=avatar)

    @override
    async def delete_bot_apps(self, bot_id: UUID) -> None:
        for slack_app in await slack.list_bot_slack_apps(db=self.db, bot_id=bot_id):
            await self._delete_app(slack_app=slack_app)

    @override
    async def verify_event(self, body: bytes, timestamp: str | None, signature: str | None) -> SlackEnvelope:
        try:
            envelope = SLACK_ENVELOPE.validate_json(body)
        except ValidationError as error:
            raise SlackEventError from error

        if isinstance(envelope, SlackUrlVerification):
            return await self._verify_challenge(
                challenge=envelope, body=body, timestamp=timestamp, signature=signature
            )

        if not await slack.exists_slack_app_for_app_id(db=self.db, app_id=envelope.api_app_id):
            raise SlackSignatureError

        slack_app = await slack.get_slack_app_for_app_id(db=self.db, app_id=envelope.api_app_id)

        if slack_app.signing_secret_sealed is None or slack_app.workspace.team_id != envelope.team_id:
            raise SlackSignatureError

        if not self._signed(
            sealed=slack_app.signing_secret_sealed, body=body, timestamp=timestamp, signature=signature
        ):
            raise SlackSignatureError

        return envelope

    async def _verify_challenge(
        self, challenge: SlackUrlVerification, body: bytes, timestamp: str | None, signature: str | None
    ) -> SlackUrlVerification:
        if await slack.exists_slack_app_awaiting_secret(db=self.db):
            return challenge

        for sealed in await slack.list_slack_app_signing_secrets(db=self.db):
            if self._signed(sealed=sealed, body=body, timestamp=timestamp, signature=signature):
                return challenge

        raise SlackSignatureError

    def _signed(self, sealed: str, body: bytes, timestamp: str | None, signature: str | None) -> bool:
        if timestamp is None or not SIGNATURE_TIMESTAMP.fullmatch(timestamp):
            return False

        if signature is None or not SIGNATURE_FORMAT.fullmatch(signature):
            return False

        try:
            signing_secret = self.secrets.open(sealed=sealed)
        except SecretUnreadableError:
            return False

        if not signing_secret.strip():
            return False

        verifier = SignatureVerifier(signing_secret=signing_secret)
        return verifier.is_valid(body=body, timestamp=timestamp, signature=signature)

    @override
    async def read_callback(self, callback: SlackEventCallback) -> Event | None:
        if callback.event.type in tuple(SlackUninstallReason):
            return await self._read_uninstall(callback=callback)

        if callback.event.type in ("reaction_added", "reaction_removed"):
            return await self._read_reaction(callback=callback)

        return await self._read_message(callback=callback)

    async def _read_reaction(self, callback: SlackEventCallback) -> SlackReactionChanged | None:
        body = callback.event
        item = body.item
        if item is None or item.type != "message" or item.channel is None or item.ts is None:
            return None
        if body.user is None or body.reaction is None or body.event_ts is None:
            return None

        target = await slack.find_reply_target(
            db=self.db,
            app_id=callback.api_app_id,
            team_id=callback.team_id,
            channel_id=item.channel,
            ts=item.ts,
            user_id=body.user,
        )
        if target is None:
            return None

        bot_id, request_id = target
        return SlackReactionChanged(
            key=f"{SlackReactionChanged.type}:{callback.team_id}:{callback.event_id}",
            occurred_at=body.event_ts,
            bot_id=bot_id,
            request_id=request_id,
            actor_id=f"slack-{callback.team_id}-{body.user}",
            emoji=body.reaction,
            added=body.type == "reaction_added",
        )

    @override
    async def forget_installation(self, app_id: str) -> None:
        if not await slack.exists_slack_app_for_app_id(db=self.db, app_id=app_id):
            return

        slack_app = await slack.get_slack_app_for_app_id(db=self.db, app_id=app_id)
        await slack.update_slack_app_uninstalled(db=self.db, slack_app=slack_app)

    async def _read_uninstall(self, callback: SlackEventCallback) -> SlackAppUninstalled | None:
        reason = SlackUninstallReason(callback.event.type)

        if not await slack.exists_slack_app_for_app_id(db=self.db, app_id=callback.api_app_id):
            return None

        slack_app = await slack.get_slack_app_for_app_id(db=self.db, app_id=callback.api_app_id)
        revoked = callback.event.tokens

        if reason is SlackUninstallReason.TOKENS_REVOKED and (
            revoked is None or slack_app.bot_user_id not in revoked.bot
        ):
            return None

        return SlackAppUninstalled(
            key=f"{SlackAppUninstalled.type}:{callback.team_id}:{callback.event_id}",
            bot_id=slack_app.bot_id,
            team_id=callback.team_id,
            app_id=callback.api_app_id,
            reason=reason,
        )

    async def _read_message(self, callback: SlackEventCallback) -> SlackMessageReceived | None:
        body = callback.event

        if body.type != MESSAGE_EVENT or body.subtype not in MESSAGE_SUBTYPES:
            return None

        if body.ts is None or body.channel is None:
            return None

        if not await slack.exists_slack_app_for_app_id(db=self.db, app_id=callback.api_app_id):
            return None

        receiver = await slack.get_slack_app_for_app_id(db=self.db, app_id=callback.api_app_id)
        author = await self._find_author(team_id=callback.team_id, user_id=body.user)

        if receiver.bot_user_id is None:
            return None

        message = SlackMessageReceived(
            key=message_key(
                event_type=SlackMessageReceived.type,
                team_id=callback.team_id,
                channel_id=body.channel,
                ts=body.ts,
            ),
            team_id=callback.team_id,
            channel_id=body.channel,
            channel_type=body.channel_type,
            ts=body.ts,
            thread_ts=body.thread_ts,
            user_id=body.user,
            author_is_bot=body.bot_id is not None or author is not None,
            posted_by_bot_id=None if author is None else author.bot_id,
            direct_to_user_id=receiver.bot_user_id if body.channel_type == DIRECT_CHANNEL else None,
            mentioned_user_ids=mentioned_users(text=body.text),
            is_thread_reply=body.thread_ts is not None and body.thread_ts != body.ts,
            text=body.text,
            files=read_attachments(ts=body.ts, files=body.files),
        )

        if author is None:
            return message

        return await self._link_echo(message=message)

    @override
    async def compose_turn(self, message: SlackMessageReceived, bot: Bot) -> TurnInput:
        slack_app = await self._require_app(bot_id=bot.id, team_id=message.team_id)
        excerpt = await self._read_thread(slack_app=slack_app, message=message)

        return TurnInput(
            context=render(
                template=CONTEXT_TEMPLATE, team_id=message.team_id, bot_user_id=slack_app.bot_user_id
            ),
            text=render(
                template=MESSAGE_TEMPLATE,
                message=message,
                earlier=excerpt.messages,
                omitted=excerpt.omitted,
                describe_size=describe_size,
            ),
            steerable=not message.files,
        )

    @override
    async def save_attachments(
        self, bot: Bot, message: SlackMessageReceived, workspace: WorkspaceFiles | None
    ) -> list[SlackUnsavedFile]:
        pending = [
            (number, attachment)
            for number, attachment in enumerate(message.files, start=1)
            if attachment.path is not None
        ]

        if not pending:
            return []

        if workspace is None:
            return [SlackUnsavedFile(number=number, reason=NO_WORKSPACE) for number, _ in pending]

        slack_app = await self._require_app(bot_id=bot.id, team_id=message.team_id)
        token = self._bot_token(slack_app=slack_app)
        files = workspace
        unsaved: list[SlackUnsavedFile] = []
        finished: set[int] = set()

        with anyio.move_on_after(ATTACHMENT_TIMEOUT):
            for number, attachment in pending:
                reason = await self._save_attachment(token=token, attachment=attachment, files=files)

                if reason is not None:
                    logger.warning(
                        "slack attachment not saved",
                        extra={"app_id": slack_app.app_id, "file_id": attachment.file_id, "reason": reason},
                    )
                    unsaved.append(SlackUnsavedFile(number=number, reason=reason))

                finished.add(number)

        unsaved.extend(
            SlackUnsavedFile(number=number, reason=TOO_SLOW)
            for number, _ in pending
            if number not in finished
        )
        return unsaved

    async def _save_attachment(
        self, token: str, attachment: SlackAttachment, files: WorkspaceFiles
    ) -> str | None:
        url, path, reason = await self._attachment_source(token=token, attachment=attachment)

        if reason is not None:
            return reason

        if url is None or path is None:
            return NO_LINK

        try:
            data = await self.api.download_file(token=token, url=url, limit=FILE_LIMIT)
        except SlackApiCallError:
            return DOWNLOAD_FAILED

        try:
            await write_file(workspace=files, path=path, data=data)
        except SlackFileError:
            return WRITE_FAILED

        return None

    async def _attachment_source(
        self, token: str, attachment: SlackAttachment
    ) -> tuple[str | None, str | None, str | None]:
        if not attachment.lookup:
            return attachment.url, attachment.path, None

        try:
            file = await self.api.read_file_info(token=token, file_id=attachment.file_id)
        except SlackApiCallError:
            return None, None, HIDDEN_FILE

        return download_url(file=file), f"{attachment.path}/{safe_name(file=file)}", skip_reason(file=file)

    @override
    async def check_observation(self, bot: Bot, event_filter: SubscriptionFilter) -> str | None:
        equals = {
            condition.field: condition.value
            for condition in event_filter.conditions
            if condition.operator is SubscriptionOperator.EQUALS and isinstance(condition.value, str)
        }
        team_id = equals.get(TEAM_FIELD)
        channel_id = equals.get(CHANNEL_FIELD)

        if not isinstance(team_id, str) or not isinstance(channel_id, str):
            return "filter on team_id and channel_id, each equal to one workspace and channel you're in"

        if not await self._has_app(bot_id=bot.id, team_id=team_id):
            return f"you have no Slack app installed in workspace {team_id}"

        slack_app = await slack.get_bot_slack_app(db=self.db, bot_id=bot.id, team_id=team_id)

        try:
            await self.api.read_history(token=self._bot_token(slack_app=slack_app), channel=channel_id)
        except SlackApiCallError as error:
            return f"you can't read channel {channel_id}: {error.reason}"

        return None

    @override
    def default_subscriptions(self, team_id: str, bot_user_id: str) -> list[SubscriptionCreate]:
        team = SubscriptionCondition(field=TEAM_FIELD, operator=SubscriptionOperator.EQUALS, value=team_id)
        from_people = SubscriptionCondition(
            field="author_is_bot", operator=SubscriptionOperator.EQUALS, value=False
        )

        return [
            SubscriptionCreate(
                event_type=SlackMessageReceived.type,
                filter=SubscriptionFilter(
                    conditions=[
                        team,
                        SubscriptionCondition(
                            field="mentioned_user_ids",
                            operator=SubscriptionOperator.CONTAINS,
                            value=bot_user_id,
                        ),
                    ],
                ),
            ),
            SubscriptionCreate(
                event_type=SlackMessageReceived.type,
                filter=SubscriptionFilter(
                    conditions=[
                        team,
                        from_people,
                        SubscriptionCondition(
                            field="direct_to_user_id", operator=SubscriptionOperator.EQUALS, value=bot_user_id
                        ),
                    ],
                ),
            ),
            SubscriptionCreate(
                event_type=SlackMessageReceived.type,
                filter=SubscriptionFilter(
                    conditions=[
                        team,
                        from_people,
                        SubscriptionCondition(
                            field="is_thread_reply", operator=SubscriptionOperator.EQUALS, value=True
                        ),
                    ],
                    in_conversation=True,
                ),
            ),
        ]

    @override
    async def post_message(
        self,
        *,
        bot_id: UUID,
        team_id: str,
        channel_id: str,
        thread_ts: str | None,
        text: str,
        initiator_user_id: UUID | None = None,
        reply_to_request_id: UUID | None = None,
    ) -> None:
        slack_app = await self._require_app(bot_id=bot_id, team_id=team_id)
        ts = await self.api.post_message(
            token=self._bot_token(slack_app=slack_app), channel=channel_id, thread_ts=thread_ts, text=text
        )
        await slack.create_slack_turn_message(
            db=self.db,
            team_id=team_id,
            channel_id=channel_id,
            ts=ts,
            bot_id=bot_id,
            initiator_user_id=initiator_user_id,
            reply_to_request_id=reply_to_request_id,
        )
        await self.events.emit(
            event=SlackMessagePosted(
                key=message_key(
                    event_type=SlackMessagePosted.type, team_id=team_id, channel_id=channel_id, ts=ts
                ),
                bot_id=bot_id,
                team_id=team_id,
                channel_id=channel_id,
                ts=ts,
                thread_ts=thread_ts,
            ),
        )

    @override
    async def post_ephemeral(
        self,
        *,
        bot_id: UUID,
        team_id: str,
        channel_id: str,
        user_id: str,
        thread_ts: str | None,
        text: str,
    ) -> None:
        if not await self._has_app(bot_id=bot_id, team_id=team_id):
            return

        slack_app = await slack.get_bot_slack_app(db=self.db, bot_id=bot_id, team_id=team_id)

        try:
            await self.api.post_ephemeral(
                token=self._bot_token(slack_app=slack_app),
                channel=channel_id,
                user=user_id,
                thread_ts=thread_ts,
                text=text,
            )
        except SlackApiCallError as error:
            logger.warning(
                "slack ephemeral failed", extra={"app_id": slack_app.app_id, "reason": error.reason}
            )

    @override
    async def find_initiator(self, message: SlackMessageReceived) -> TurnInitiator | None:
        if message.user_id is None:
            return None

        if message.author_is_bot:
            return await self._posted_initiator(message=message)

        external_id = member_identity(team_id=message.team_id, user_id=message.user_id)

        known = await users.find_identity(db=self.db, plugin=PLUGIN_NAME, external_id=external_id)

        if known is not None:
            return TurnInitiator(user_id=known.user_id)

        email = await self._read_member_email(message=message)

        if email is None:
            return None

        return TurnInitiator(
            identity=VerifiedIdentity(plugin=PLUGIN_NAME, external_id=external_id, email=email)
        )

    async def _posted_initiator(self, message: SlackMessageReceived) -> TurnInitiator | None:
        if not await slack.exists_slack_turn_message(
            db=self.db, team_id=message.team_id, channel_id=message.channel_id, ts=message.ts
        ):
            return None

        posted = await slack.get_slack_turn_message(
            db=self.db, team_id=message.team_id, channel_id=message.channel_id, ts=message.ts
        )

        if posted.initiator_user_id is None:
            return None

        return TurnInitiator(user_id=posted.initiator_user_id)

    async def _read_member_email(self, message: SlackMessageReceived) -> str | None:
        if message.user_id is None or not await slack.exists_installed_slack_app(
            db=self.db, team_id=message.team_id
        ):
            return None

        reader = await slack.get_installed_slack_app(db=self.db, team_id=message.team_id)

        try:
            member = await self.api.read_member(
                token=self._bot_token(slack_app=reader), user_id=message.user_id
            )
        except SlackApiCallError as error:
            logger.warning("slack member lookup failed", extra={"reason": error.reason})
            return None

        if member.user.is_bot or member.user.deleted:
            return None

        return member.user.profile.email

    @override
    async def show_typing(self, bot_id: UUID, team_id: str, channel_id: str, thread_ts: str) -> bool:
        return await self._set_status(
            bot_id=bot_id, team_id=team_id, channel_id=channel_id, thread_ts=thread_ts, status=TYPING_STATUS
        )

    @override
    async def clear_typing(self, bot_id: UUID, team_id: str, channel_id: str, thread_ts: str) -> None:
        await self._set_status(
            bot_id=bot_id, team_id=team_id, channel_id=channel_id, thread_ts=thread_ts, status=""
        )

    @override
    async def add_reaction(self, bot_id: UUID, team_id: str, channel_id: str, ts: str, name: str) -> None:
        if not await self._has_app(bot_id=bot_id, team_id=team_id):
            return

        slack_app = await slack.get_bot_slack_app(db=self.db, bot_id=bot_id, team_id=team_id)

        try:
            await self.api.add_reaction(
                token=self._bot_token(slack_app=slack_app), channel=channel_id, ts=ts, name=name
            )
        except SlackApiCallError as error:
            logger.warning(
                "slack reaction failed", extra={"app_id": slack_app.app_id, "reason": error.reason}
            )

    @override
    async def share_file(
        self, bot: Bot, origin: Event | None, workspace: WorkspaceFiles | None, upload: SlackFileCreate
    ) -> SlackFileSharedDetail:
        if not isinstance(origin, SlackMessageReceived):
            raise SlackTargetError(
                reason="files can only be shared in the Slack conversation you're answering"
            )

        if workspace is None:
            raise SlackFileError(reason="you have no workspace to share files from")

        slack_app = await self._require_app(bot_id=bot.id, team_id=origin.team_id)
        data = await read_file(workspace=workspace, path=upload.path, limit=FILE_LIMIT)
        name = PurePosixPath(upload.path.replace("\\", "/")).name

        try:
            with anyio.fail_after(UPLOAD_TIMEOUT):
                uploaded = await self.api.upload_file(
                    token=self._bot_token(slack_app=slack_app),
                    channel=origin.channel_id,
                    thread_ts=origin.thread_root,
                    content=data,
                    filename=name,
                    title=upload.title or name,
                    comment=upload.text,
                )
        except SlackApiCallError as error:
            raise SlackFileError(reason=f"Slack refused the upload: {error.reason}") from error
        except TimeoutError as error:
            raise SlackFileError(
                reason=f"Slack didn't finish the upload within {UPLOAD_TIMEOUT} seconds; check the "
                "conversation before sending it again, since it may still appear"
            ) from error
        except SlackUploadUnconfirmedError as error:
            raise SlackFileError(
                reason=f"the connection to Slack failed during the upload ({error.reason}); check the "
                "conversation before sending it again, since it may still appear"
            ) from error

        await self.events.emit(
            event=SlackFileShared(
                bot_id=bot.id,
                team_id=origin.team_id,
                channel_id=origin.channel_id,
                thread_ts=origin.thread_root,
                file_id=uploaded.id,
                name=name,
                size=len(data),
            )
        )
        return SlackFileSharedDetail(
            file_id=uploaded.id,
            name=name,
            size=len(data),
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
        )

    @override
    async def plan_message(
        self,
        bot: Bot,
        draft: SlackMessageCreate,
        origin: Event | None,
        initiator_user_id: UUID | None,
    ) -> SlackMessageRequested:
        source = origin if isinstance(origin, SlackMessageReceived) else None
        team_id = draft.team_id or (None if source is None else source.team_id)
        apps = await slack.list_bot_slack_apps(db=self.db, bot_id=bot.id)
        installed = [app.workspace.team_id for app in apps if app.status in USABLE_APP_STATUSES]

        if team_id is None and len(installed) == 1:
            team_id = installed[0]

        if team_id is None or team_id not in installed:
            raise SlackTargetError(reason=f"set team_id to one of your Slack workspaces: {installed}")

        in_origin = source is not None and source.team_id == team_id and source.channel_id == draft.channel_id

        if not in_origin and not await self._covers(bot=bot, team_id=team_id, channel_id=draft.channel_id):
            raise SlackTargetError(
                reason=f"you can only post where you're subscribed; subscribe to {draft.channel_id} first"
            )

        return SlackMessageRequested(
            bot_id=bot.id,
            team_id=team_id,
            channel_id=draft.channel_id,
            thread_ts=draft.thread_ts,
            text=draft.text,
            initiator_user_id=initiator_user_id,
            hops=0 if origin is None else origin.hops + 1,
        )

    async def _covers(self, bot: Bot, team_id: str, channel_id: str) -> bool:
        for subscription in await subscriptions.list_bot_subscriptions(db=self.db, bot_id=bot.id):
            if subscription.event_type != SlackMessageReceived.type:
                continue

            equals = {
                condition.field: condition.value
                for condition in subscription.filter.conditions
                if condition.operator is SubscriptionOperator.EQUALS
            }

            if equals.get(TEAM_FIELD) == team_id and equals.get(CHANNEL_FIELD, channel_id) == channel_id:
                return True

        return False

    async def _find_author(self, team_id: str, user_id: str | None) -> SlackApp | None:
        if user_id is None or not await slack.exists_slack_app_for_bot_user(
            db=self.db, team_id=team_id, bot_user_id=user_id
        ):
            return None

        return await slack.get_slack_app_for_bot_user(db=self.db, team_id=team_id, bot_user_id=user_id)

    async def _link_echo(self, message: SlackMessageReceived) -> SlackMessageReceived:
        posted = await self.store.find_event(
            db=self.db,
            key=message_key(
                event_type=SlackMessagePosted.type,
                team_id=message.team_id,
                channel_id=message.channel_id,
                ts=message.ts,
            ),
        )

        if posted is None:
            return message.model_copy(update={"hops": max(self.hop_limit - 1, 0)})

        return message.model_copy(
            update={
                "causation_id": posted.id,
                "correlation_id": posted.chain_id,
                "trace_parent": posted.trace_parent,
                "hops": posted.hops,
            },
        )

    async def _read_thread(self, slack_app: SlackApp, message: SlackMessageReceived) -> SlackThreadExcerpt:
        if not message.is_thread_reply or message.thread_ts is None:
            return SlackThreadExcerpt(messages=[], omitted=0)

        seen = await self._last_seen(bot_id=slack_app.bot_id, message=message)

        try:
            replies = await self.api.list_replies(
                token=self._bot_token(slack_app=slack_app),
                channel=message.channel_id,
                ts=message.thread_ts,
                oldest=seen,
                latest=message.ts,
            )
        except SlackApiCallError as error:
            logger.warning(
                "slack thread read failed", extra={"app_id": slack_app.app_id, "reason": error.reason}
            )
            return SlackThreadExcerpt(messages=[], omitted=0)

        floor = 0.0 if seen is None else float(seen)
        earlier = [reply for reply in replies if floor < float(reply.ts) < float(message.ts)]
        own = [index for index, reply in enumerate(earlier) if reply.user == slack_app.bot_user_id]
        unseen = earlier[own[-1] + 1 :] if own else earlier

        if len(unseen) <= THREAD_LIMIT:
            return SlackThreadExcerpt(messages=unseen, omitted=0)

        root = [reply for reply in unseen[:1] if reply.ts == message.thread_ts]
        recent = unseen[len(unseen) - THREAD_LIMIT + len(root) :]
        return SlackThreadExcerpt(messages=root + recent, omitted=len(unseen) - len(root) - len(recent))

    async def _last_seen(self, bot_id: UUID, message: SlackMessageReceived) -> str | None:
        turn = await self.history.find_last_turn(bot_id=bot_id, conversation_key=message.conversation_key)

        if turn is None:
            return None

        origin = await self.store.get_event(db=self.db, event_id=turn.origin_event_id)
        return origin.ts if isinstance(origin, SlackMessageReceived) else None

    async def _has_app(self, bot_id: UUID, team_id: str) -> bool:
        return await slack.exists_bot_slack_app(db=self.db, bot_id=bot_id, team_id=team_id)

    async def _require_app(self, bot_id: UUID, team_id: str) -> SlackApp:
        if not await self._has_app(bot_id=bot_id, team_id=team_id):
            raise SlackAppMissingError(team_id=team_id)

        slack_app = await slack.get_bot_slack_app(db=self.db, bot_id=bot_id, team_id=team_id)

        if slack_app.bot_token_sealed is None:
            raise SlackAppMissingError(team_id=team_id)

        return slack_app

    async def _set_status(
        self, bot_id: UUID, team_id: str, channel_id: str, thread_ts: str, status: str
    ) -> bool:
        if not await self._has_app(bot_id=bot_id, team_id=team_id):
            return False

        slack_app = await slack.get_bot_slack_app(db=self.db, bot_id=bot_id, team_id=team_id)

        try:
            await self.api.set_status(
                token=self._bot_token(slack_app=slack_app),
                channel=channel_id,
                thread_ts=thread_ts,
                status=status,
            )
        except SlackApiCallError as error:
            logger.warning("slack status failed", extra={"app_id": slack_app.app_id, "reason": error.reason})
            return False

        return True

    async def _create_app(self, slack_app: SlackApp, bot: Bot) -> None:
        manifest = self._manifest(bot=bot)

        try:
            token = await self._config_token(workspace=slack_app.workspace)
            creation = await self.api.create_app(token=token, manifest=manifest)
        except SlackApiCallError as error:
            logger.warning("slack app creation failed", extra={"bot": bot.name, "reason": error.reason})
            await slack.update_slack_app_failure(db=self.db, slack_app=slack_app, failure_reason=error.reason)
            await self.events.emit(
                event=SlackAppFailed(bot_id=bot.id, team_id=slack_app.workspace.team_id, reason=error.reason)
            )
            return

        await slack.update_slack_app_creation(
            db=self.db,
            slack_app=slack_app,
            app_id=creation.app_id,
            client_id=creation.credentials.client_id,
            client_secret_sealed=self.secrets.seal(value=creation.credentials.client_secret),
            signing_secret_sealed=self.secrets.seal(value=creation.credentials.signing_secret),
            manifest_digest=_digest(manifest=manifest),
        )
        await self.events.emit(
            event=SlackAppCreated(bot_id=bot.id, team_id=slack_app.workspace.team_id, app_id=creation.app_id)
        )
        await self._set_icon(slack_app=slack_app, avatar=bot.avatar)

    async def _set_icon(self, slack_app: SlackApp, avatar: BotAvatar) -> None:
        digest = avatar_digest(avatar=avatar)

        if slack_app.app_id is None or digest == slack_app.icon_digest or not self._configured():
            return

        image = await render_avatar(avatar=avatar, size=ICON_SIZE)

        try:
            token = await self._config_token(workspace=slack_app.workspace)
            await self.api.set_icon(token=token, app_id=slack_app.app_id, image=image)
        except SlackApiCallError as error:
            logger.warning(
                "slack app icon update failed", extra={"app": slack_app.app_id, "reason": error.reason}
            )
            return

        await slack.update_slack_app_icon(db=self.db, slack_app=slack_app, icon_digest=digest)

    async def _update_app(self, slack_app: SlackApp, bot: Bot) -> None:
        if slack_app.app_id is None or not self._configured():
            return

        manifest = self._manifest(bot=bot)
        digest = _digest(manifest=manifest)

        if digest == slack_app.manifest_digest:
            return

        try:
            token = await self._config_token(workspace=slack_app.workspace)
            update = await self.api.update_app(token=token, app_id=slack_app.app_id, manifest=manifest)
        except SlackApiCallError as error:
            logger.warning("slack app update failed", extra={"app": slack_app.app_id, "reason": error.reason})
            return

        await slack.update_slack_app_manifest(
            db=self.db,
            slack_app=slack_app,
            manifest_digest=digest,
            status=_updated_status(status=slack_app.status, permissions_updated=update.permissions_updated),
        )

    async def _delete_app(self, slack_app: SlackApp) -> None:
        if slack_app.app_id is not None and self._configured():
            try:
                token = await self._config_token(workspace=slack_app.workspace)
                await self.api.delete_app(token=token, app_id=slack_app.app_id)
            except SlackApiCallError as error:
                logger.warning(
                    "slack app deletion failed", extra={"app": slack_app.app_id, "reason": error.reason}
                )

        deleted = SlackAppDeleted(
            bot_id=slack_app.bot_id, team_id=slack_app.workspace.team_id, app_id=slack_app.app_id
        )
        await slack.delete_slack_app(db=self.db, slack_app=slack_app)
        await self.events.emit(event=deleted)

    async def _config_token(self, workspace: SlackWorkspace) -> str:
        locked = await slack.get_slack_workspace_for_update(db=self.db, workspace_id=workspace.id)

        if locked.access_expires_at - CONFIG_TOKEN_MARGIN > utc_now():
            return self.secrets.open(sealed=locked.access_token_sealed)

        rotation = await self.api.rotate_token(
            refresh_token=self.secrets.open(sealed=locked.refresh_token_sealed)
        )
        await self._store_rotation(workspace=locked, rotation=rotation)
        return rotation.token

    async def _store_rotation(
        self, workspace: SlackWorkspace, rotation: SlackTokenRotation
    ) -> SlackWorkspace:
        return await slack.update_slack_workspace_tokens(
            db=self.db,
            workspace=workspace,
            user_id=rotation.user_id,
            refresh_token_sealed=self.secrets.seal(value=rotation.refresh_token),
            access_token_sealed=self.secrets.seal(value=rotation.token),
            access_expires_at=datetime.fromtimestamp(rotation.exp, tz=UTC),
        )

    def _app_outcome(self, slack_app: SlackApp, bot: Bot) -> str | None:
        if slack_app.status is SlackAppStatus.FAILED:
            return APP_FAILED_REPLY.format(name=bot.display_name, reason=slack_app.failure_reason)

        if slack_app.status is SlackAppStatus.INSTALLED:
            return APP_INSTALLED_REPLY.format(name=bot.display_name)

        detail = self._describe(slack_app=slack_app)

        if detail.install_url is None:
            return (
                APP_INSTALLED_REPLY.format(name=bot.display_name)
                if slack_app.status is SlackAppStatus.OUTDATED
                else None
            )

        reply = APP_OUTDATED_REPLY if slack_app.status is SlackAppStatus.OUTDATED else APP_READY_REPLY
        return reply.format(name=bot.display_name, url=detail.install_url)

    def _describe(self, slack_app: SlackApp) -> SlackAppDetail:
        installable = slack_app.status in INSTALLABLE_APP_STATUSES and slack_app.client_id is not None

        return SlackAppDetail(
            team_id=slack_app.workspace.team_id,
            status=slack_app.status,
            failure_reason=slack_app.failure_reason,
            app_id=slack_app.app_id,
            bot_user_id=slack_app.bot_user_id,
            install_url=self._install_url(slack_app=slack_app)
            if installable and self._configured()
            else None,
            updated_at=slack_app.updated_at,
        )

    def _install_url(self, slack_app: SlackApp) -> str:
        query = urlencode(
            {
                "client_id": slack_app.client_id,
                "scope": ",".join(BOT_SCOPES),
                "redirect_uri": self._url(path=CALLBACK_PATH),
                "state": self.secrets.seal(value=slack_app.id.hex),
                "team": slack_app.workspace.team_id,
            },
        )
        return f"{AUTHORIZE_URL}?{query}"

    def _read_state(self, state: str) -> UUID:
        try:
            return UUID(hex=self.secrets.open(sealed=state, max_age=INSTALL_LINK_LIFETIME))
        except (SecretUnreadableError, ValueError) as error:
            raise SlackInstallError(reason="the install link is invalid or has expired") from error

    def _manifest(self, bot: Bot) -> SlackManifest:
        return SlackManifest(
            display_information=SlackManifestDisplay(
                name=bot.display_name[:APP_NAME_LIMIT],
                description=_shorten(text=bot.description, limit=APP_DESCRIPTION_LIMIT),
            ),
            features=SlackManifestFeatures(
                bot_user=SlackManifestBotUser(display_name=bot.display_name, always_online=True),
                app_home=SlackManifestAppHome(
                    messages_tab_enabled=True, messages_tab_read_only_enabled=False
                ),
            ),
            oauth_config=SlackManifestOauth(
                redirect_urls=[self._url(path=CALLBACK_PATH)],
                scopes=SlackManifestScopes(bot=list(BOT_SCOPES)),
            ),
            settings=SlackManifestSettings(
                event_subscriptions=SlackManifestEvents(
                    request_url=self._url(path=EVENTS_PATH),
                    bot_events=list(BOT_EVENTS),
                ),
                org_deploy_enabled=False,
                socket_mode_enabled=False,
                token_rotation_enabled=False,
            ),
        )

    def _bot_token(self, slack_app: SlackApp) -> str:
        if slack_app.bot_token_sealed is None:
            raise SlackApiCallError(reason="the bot's Slack app isn't installed")

        return self.secrets.open(sealed=slack_app.bot_token_sealed)

    def _url(self, path: str) -> str:
        if self.public_url is None:
            raise SlackNotConfiguredError

        return f"{str(self.public_url).rstrip('/')}{path}"

    def _configured(self) -> bool:
        return self.public_url is not None and self.secrets.available()

    def _require_configured(self) -> None:
        if not self._configured():
            raise SlackNotConfiguredError


def slack_app_key(slack_app_id: UUID) -> str:
    return f"slack-app:{slack_app_id}"


def _messages_url(app_id: str, team_id: str) -> str:
    return f"{APP_REDIRECT_URL}?{urlencode({'app': app_id, 'team': team_id})}"


def _digest(manifest: SlackManifest) -> str:
    return hashlib.sha256(manifest.model_dump_json().encode()).hexdigest()


def _shorten(text: str, limit: int) -> str:
    return text if len(text) <= limit else f"{text[: limit - 1].rstrip()}…"


def _updated_status(status: SlackAppStatus, permissions_updated: bool) -> SlackAppStatus:
    if not permissions_updated:
        return status

    if status in USABLE_APP_STATUSES:
        return SlackAppStatus.OUTDATED

    return SlackAppStatus.CREATED
