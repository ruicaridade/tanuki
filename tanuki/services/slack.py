import hashlib
import logging
from datetime import UTC, datetime, timedelta
from typing import override
from urllib.parse import urlencode
from uuid import UUID

from pydantic import AnyHttpUrl, ValidationError
from slack_sdk.signature import SignatureVerifier
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.secret import SecretUnreadableError
from tanuki.errors.slack import (
    SlackApiCallError,
    SlackEventError,
    SlackGrantError,
    SlackInstallError,
    SlackNotConfiguredError,
    SlackSignatureError,
    SlackWorkspaceNotFoundError,
)
from tanuki.lib.clock import as_utc, utc_now
from tanuki.models.bot import Bot
from tanuki.models.slack import SlackApp, SlackWorkspace
from tanuki.proto.secret import SecretSealProtocol
from tanuki.proto.slack import (
    BotSlackProtocol,
    SlackApiProtocol,
    SlackAppProtocol,
    SlackMessengerProtocol,
    SlackSyncProtocol,
    SlackWorkspaceProtocol,
)
from tanuki.queries import slack
from tanuki.schema.slack import (
    SLACK_ENVELOPE,
    SlackAppDetail,
    SlackAppStatus,
    SlackEnvelope,
    SlackManifest,
    SlackManifestAppHome,
    SlackManifestBotUser,
    SlackManifestDisplay,
    SlackManifestEvents,
    SlackManifestFeatures,
    SlackManifestOauth,
    SlackManifestScopes,
    SlackManifestSettings,
    SlackThreadMessage,
    SlackTokenRotation,
    SlackUrlVerification,
    SlackWorkspaceCreate,
)

EVENTS_PATH = "/slack/events"
CALLBACK_PATH = "/slack/oauth/callback"
AUTHORIZE_URL = "https://slack.com/oauth/v2/authorize"
APP_REDIRECT_URL = "https://slack.com/app_redirect"
INSTALL_LINK_LIFETIME = timedelta(minutes=30)
CONFIG_TOKEN_MARGIN = timedelta(minutes=5)
APP_NAME_LIMIT = 35
APP_DESCRIPTION_LIMIT = 140
BOT_SCOPES = (
    "app_mentions:read",
    "channels:history",
    "channels:read",
    "chat:write",
    "groups:history",
    "groups:read",
    "im:history",
    "im:read",
    "im:write",
    "mpim:history",
    "reactions:write",
    "users:read",
)
TYPING_STATUS = "is typing..."
THREAD_LIMIT = 30
BOT_EVENTS = ("app_mention", "message.channels", "message.groups", "message.im", "message.mpim")

logger = logging.getLogger(__name__)


class SlackService(
    SlackWorkspaceProtocol, SlackAppProtocol, BotSlackProtocol, SlackSyncProtocol, SlackMessengerProtocol
):
    @override
    async def post_reply(self, slack_app: SlackApp, channel: str, thread_ts: str | None, text: str) -> str:
        return await self.api.post_message(
            token=self._bot_token(slack_app=slack_app), channel=channel, thread_ts=thread_ts, text=text
        )

    @override
    async def show_typing(self, slack_app: SlackApp, channel: str, thread_ts: str) -> None:
        await self._set_status(
            slack_app=slack_app, channel=channel, thread_ts=thread_ts, status=TYPING_STATUS
        )

    @override
    async def clear_typing(self, slack_app: SlackApp, channel: str, thread_ts: str) -> None:
        await self._set_status(slack_app=slack_app, channel=channel, thread_ts=thread_ts, status="")

    @override
    async def read_thread(
        self, slack_app: SlackApp, channel: str, thread_ts: str, after_ts: str | None, before_ts: str
    ) -> list[SlackThreadMessage]:
        try:
            messages = await self.api.list_replies(
                token=self._bot_token(slack_app=slack_app), channel=channel, ts=thread_ts, limit=THREAD_LIMIT
            )
        except SlackApiCallError as error:
            logger.warning(
                "slack thread read failed", extra={"app_id": slack_app.app_id, "reason": error.reason}
            )
            return []

        return [
            message
            for message in messages
            if float(message.ts) < float(before_ts)
            and (after_ts is None or float(message.ts) > float(after_ts))
        ]

    def __init__(
        self,
        db: AsyncSession,
        api: SlackApiProtocol,
        secrets: SecretSealProtocol,
        public_url: AnyHttpUrl | None,
    ) -> None:
        self.db = db
        self.api = api
        self.secrets = secrets
        self.public_url = public_url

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

        return await slack.create_slack_workspace(
            db=self.db,
            team_id=rotation.team_id,
            user_id=rotation.user_id,
            refresh_token_sealed=self.secrets.seal(value=rotation.refresh_token),
            access_token_sealed=self.secrets.seal(value=rotation.token),
            access_expires_at=datetime.fromtimestamp(rotation.exp, tz=UTC),
        )

    @override
    async def list_workspaces(self) -> list[SlackWorkspace]:
        return list(await slack.list_slack_workspaces(db=self.db))

    @override
    async def get_workspace(self, team_id: str) -> SlackWorkspace:
        if not await slack.exists_slack_workspace(db=self.db, team_id=team_id):
            raise SlackWorkspaceNotFoundError(team_id=team_id)

        return await slack.get_slack_workspace(db=self.db, team_id=team_id)

    @override
    async def delete_workspace(self, workspace: SlackWorkspace) -> None:
        for slack_app in await slack.list_workspace_slack_apps(db=self.db, workspace=workspace):
            await self._delete_app(slack_app=slack_app)

        await slack.delete_slack_workspace(db=self.db, workspace=workspace)

    @override
    async def list_apps(self, bot: Bot) -> list[SlackAppDetail]:
        return [
            self._describe(slack_app=slack_app)
            for slack_app in await slack.list_bot_slack_apps(db=self.db, bot=bot)
        ]

    @override
    async def connect_app(self, bot: Bot, team_id: str) -> SlackAppDetail:
        self._require_configured()
        workspace = await self.get_workspace(team_id=team_id)

        if await slack.exists_bot_slack_app(db=self.db, bot=bot, workspace=workspace):
            slack_app = await slack.get_bot_slack_app(db=self.db, bot=bot, workspace=workspace)
        else:
            slack_app = await slack.create_slack_app(db=self.db, bot=bot, workspace=workspace)

        if slack_app.app_id is None:
            await self._create_app(slack_app=slack_app)

        return self._describe(slack_app=slack_app)

    @override
    async def install_app(self, state: str, code: str | None, error: str | None) -> str:
        if error is not None or code is None:
            raise SlackInstallError(reason=f"Slack didn't install the app: {error or 'no code was returned'}")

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
            installer_user_id=installation.authed_user.id,
        )
        return _messages_url(app_id=installation.app_id, team_id=installation.team.id)

    @override
    async def verify_event(self, body: bytes, timestamp: str | None, signature: str | None) -> SlackEnvelope:
        try:
            envelope = SLACK_ENVELOPE.validate_json(body)
        except ValidationError as error:
            raise SlackEventError from error

        if isinstance(envelope, SlackUrlVerification):
            return envelope

        if timestamp is None or signature is None:
            raise SlackSignatureError

        if not await slack.exists_slack_app_for_app_id(db=self.db, app_id=envelope.api_app_id):
            raise SlackSignatureError

        slack_app = await slack.get_slack_app_for_app_id(db=self.db, app_id=envelope.api_app_id)

        if slack_app.signing_secret_sealed is None:
            raise SlackSignatureError

        verifier = SignatureVerifier(signing_secret=self.secrets.open(sealed=slack_app.signing_secret_sealed))

        if not verifier.is_valid(body=body, timestamp=timestamp, signature=signature):
            raise SlackSignatureError

        return envelope

    @override
    async def update_bot_apps(self, bot: Bot) -> None:
        for slack_app in await slack.list_bot_slack_apps(db=self.db, bot=bot):
            await self._update_app(slack_app=slack_app)

    @override
    async def delete_bot_apps(self, bot: Bot) -> None:
        for slack_app in await slack.list_bot_slack_apps(db=self.db, bot=bot):
            await self._delete_app(slack_app=slack_app)

    @override
    async def sync_apps(self) -> None:
        for slack_app in await slack.list_slack_apps(db=self.db):
            await self._update_app(slack_app=slack_app)

    async def _create_app(self, slack_app: SlackApp) -> None:
        manifest = self._manifest(bot=slack_app.bot)

        try:
            token = await self._config_token(workspace=slack_app.workspace)
            creation = await self.api.create_app(token=token, manifest=manifest)
        except SlackApiCallError as error:
            logger.warning(
                "slack app creation failed", extra={"bot": slack_app.bot.name, "reason": error.reason}
            )
            await slack.update_slack_app_failure(db=self.db, slack_app=slack_app, failure_reason=error.reason)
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

    async def _update_app(self, slack_app: SlackApp) -> None:
        if slack_app.app_id is None or not self._configured():
            return

        manifest = self._manifest(bot=slack_app.bot)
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
            status=SlackAppStatus.CREATED if update.permissions_updated else slack_app.status,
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

        await slack.delete_slack_app(db=self.db, slack_app=slack_app)

    async def _config_token(self, workspace: SlackWorkspace) -> str:
        locked = await slack.get_slack_workspace_for_update(db=self.db, workspace_id=workspace.id)

        if as_utc(moment=locked.access_expires_at) - CONFIG_TOKEN_MARGIN > utc_now():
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

    def _describe(self, slack_app: SlackApp) -> SlackAppDetail:
        installable = slack_app.status is SlackAppStatus.CREATED and slack_app.client_id is not None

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
        display_name = bot.name.replace("_", " ").title()

        return SlackManifest(
            display_information=SlackManifestDisplay(
                name=display_name[:APP_NAME_LIMIT],
                description=_shorten(text=bot.description, limit=APP_DESCRIPTION_LIMIT),
            ),
            features=SlackManifestFeatures(
                bot_user=SlackManifestBotUser(display_name=display_name, always_online=True),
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

    async def _set_status(self, slack_app: SlackApp, channel: str, thread_ts: str, status: str) -> None:
        try:
            await self.api.set_status(
                token=self._bot_token(slack_app=slack_app),
                channel=channel,
                thread_ts=thread_ts,
                status=status,
            )
        except SlackApiCallError as error:
            logger.warning("slack status failed", extra={"app_id": slack_app.app_id, "reason": error.reason})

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


def _messages_url(app_id: str, team_id: str) -> str:
    return f"{APP_REDIRECT_URL}?{urlencode({'app': app_id, 'team': team_id})}"


def _digest(manifest: SlackManifest) -> str:
    return hashlib.sha256(manifest.model_dump_json().encode()).hexdigest()


def _shorten(text: str, limit: int) -> str:
    return text if len(text) <= limit else f"{text[: limit - 1].rstrip()}…"
