import logging
from datetime import timedelta
from urllib.parse import urlencode
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.secret import SecretUnreadableError
from tanuki.lib.avatars import avatar_digest, render_avatar
from tanuki.lib.engine.events import EventSink
from tanuki.lib.secrets import SecretSeal
from tanuki.models.bot import Bot
from tanuki.plugins.integrations.slack import queries as slack
from tanuki.plugins.integrations.slack.api import SlackApiService
from tanuki.plugins.integrations.slack.defaults import default_subscriptions
from tanuki.plugins.integrations.slack.errors import (
    SlackApiCallError,
    SlackInstallError,
)
from tanuki.plugins.integrations.slack.events import (
    SlackAppCreated,
    SlackAppDeleted,
    SlackAppFailed,
    SlackAppInstalled,
    SlackAppRequested,
    SlackMessageRequested,
    SlackReply,
    SlackWorkspaceRemoved,
)
from tanuki.plugins.integrations.slack.manifest import (
    BOT_SCOPES,
    CALLBACK_PATH,
    build_manifest,
    manifest_digest,
)
from tanuki.plugins.integrations.slack.models import SlackApp
from tanuki.plugins.integrations.slack.schema import (
    INSTALLABLE_APP_STATUSES,
    USABLE_APP_STATUSES,
    SlackAppDetail,
    SlackAppStatus,
)
from tanuki.plugins.integrations.slack.setup import SlackSetup
from tanuki.plugins.integrations.slack.workspaces import SlackWorkspaces
from tanuki.proto import SubscriptionManageProtocol
from tanuki.queries import bot as bots
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.subscription import SubscriptionOrigin

AUTHORIZE_URL = "https://slack.com/oauth/v2/authorize"
APP_REDIRECT_URL = "https://slack.com/app_redirect"
INSTALL_LINK_LIFETIME = timedelta(minutes=30)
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
SUBSCRIPTION_CREATOR = "slack"
ICON_SIZE = 1024

logger = logging.getLogger(__name__)


class SlackApps:
    def __init__(
        self,
        *,
        db: AsyncSession,
        api: SlackApiService,
        secrets: SecretSeal,
        setup: SlackSetup,
        workspaces: SlackWorkspaces,
        events: EventSink,
        subscriptions: SubscriptionManageProtocol,
    ) -> None:
        self.db = db
        self.api = api
        self.secrets = secrets
        self.setup = setup
        self.workspaces = workspaces
        self.events = events
        self.subscriptions = subscriptions

    async def list_apps(self, bot: Bot) -> list[SlackAppDetail]:
        return [
            self._describe(slack_app=slack_app)
            for slack_app in await slack.list_bot_slack_apps(db=self.db, bot_id=bot.id)
        ]

    async def connect_app(self, bot: Bot, team_id: str, reply: SlackReply | None) -> SlackAppDetail:
        self.setup.require_configured()
        workspace = await self.workspaces.get(team_id=team_id)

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
                redirect_uri=self.setup.url(path=CALLBACK_PATH),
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

    async def subscribe_defaults(self, bot_id: UUID, team_id: str, bot_user_id: str) -> None:
        if not await bots.exists_bot_id(db=self.db, bot_id=bot_id):
            return

        bot = await bots.get_bot_by_id(db=self.db, bot_id=bot_id)

        for draft in default_subscriptions(team_id=team_id, bot_user_id=bot_user_id):
            await self.subscriptions.ensure_subscription(
                bot=bot,
                draft=draft,
                created_by=SUBSCRIPTION_CREATOR,
                created_by_user_id=None,
                origin=SubscriptionOrigin.SYSTEM,
            )

    async def update_bot_apps(self, bot_id: UUID) -> None:
        if not await bots.exists_bot_id(db=self.db, bot_id=bot_id):
            return

        bot = await bots.get_bot_by_id(db=self.db, bot_id=bot_id)

        for slack_app in await slack.list_bot_slack_apps(db=self.db, bot_id=bot_id):
            await self._update_app(slack_app=slack_app, bot=bot)

    async def update_bot_icons(self, bot_id: UUID, avatar: BotAvatar) -> None:
        for slack_app in await slack.list_bot_slack_apps(db=self.db, bot_id=bot_id):
            await self._set_icon(slack_app=slack_app, avatar=avatar)

    async def delete_bot_apps(self, bot_id: UUID) -> None:
        for slack_app in await slack.list_bot_slack_apps(db=self.db, bot_id=bot_id):
            await self._delete_app(slack_app=slack_app)

    async def remove_workspace(self, team_id: str) -> None:
        if not await slack.exists_slack_workspace(db=self.db, team_id=team_id):
            return

        workspace = await slack.get_slack_workspace(db=self.db, team_id=team_id)

        for slack_app in await slack.list_workspace_slack_apps(db=self.db, workspace=workspace):
            await self._delete_app(slack_app=slack_app)

        await slack.delete_slack_workspace(db=self.db, workspace=workspace)
        await self.events.emit(event=SlackWorkspaceRemoved(team_id=team_id))

    async def forget_installation(self, app_id: str) -> None:
        if not await slack.exists_slack_app_for_app_id(db=self.db, app_id=app_id):
            return

        slack_app = await slack.get_slack_app_for_app_id(db=self.db, app_id=app_id)
        await slack.update_slack_app_uninstalled(db=self.db, slack_app=slack_app)

    async def _create_app(self, slack_app: SlackApp, bot: Bot) -> None:
        manifest = build_manifest(bot=bot, setup=self.setup)

        try:
            token = await self.workspaces.config_token(workspace=slack_app.workspace)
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
            manifest_digest=manifest_digest(manifest=manifest),
        )
        await self.events.emit(
            event=SlackAppCreated(bot_id=bot.id, team_id=slack_app.workspace.team_id, app_id=creation.app_id)
        )
        await self._set_icon(slack_app=slack_app, avatar=bot.avatar)

    async def _set_icon(self, slack_app: SlackApp, avatar: BotAvatar) -> None:
        digest = avatar_digest(avatar=avatar)

        if slack_app.app_id is None or digest == slack_app.icon_digest or not self.setup.configured():
            return

        image = await render_avatar(avatar=avatar, size=ICON_SIZE)

        try:
            token = await self.workspaces.config_token(workspace=slack_app.workspace)
            await self.api.set_icon(token=token, app_id=slack_app.app_id, image=image)
        except SlackApiCallError as error:
            logger.warning(
                "slack app icon update failed", extra={"app": slack_app.app_id, "reason": error.reason}
            )
            return

        await slack.update_slack_app_icon(db=self.db, slack_app=slack_app, icon_digest=digest)

    async def _update_app(self, slack_app: SlackApp, bot: Bot) -> None:
        if slack_app.app_id is None or not self.setup.configured():
            return

        manifest = build_manifest(bot=bot, setup=self.setup)
        digest = manifest_digest(manifest=manifest)

        if digest == slack_app.manifest_digest:
            return

        try:
            token = await self.workspaces.config_token(workspace=slack_app.workspace)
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
        if slack_app.app_id is not None and self.setup.configured():
            try:
                token = await self.workspaces.config_token(workspace=slack_app.workspace)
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
            if installable and self.setup.configured()
            else None,
            updated_at=slack_app.updated_at,
        )

    def _install_url(self, slack_app: SlackApp) -> str:
        query = urlencode(
            {
                "client_id": slack_app.client_id,
                "scope": ",".join(BOT_SCOPES),
                "redirect_uri": self.setup.url(path=CALLBACK_PATH),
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


def slack_app_key(slack_app_id: UUID) -> str:
    return f"slack-app:{slack_app_id}"


def _messages_url(app_id: str, team_id: str) -> str:
    return f"{APP_REDIRECT_URL}?{urlencode({'app': app_id, 'team': team_id})}"


def _updated_status(status: SlackAppStatus, permissions_updated: bool) -> SlackAppStatus:
    if not permissions_updated:
        return status

    if status in USABLE_APP_STATUSES:
        return SlackAppStatus.OUTDATED

    return SlackAppStatus.CREATED
