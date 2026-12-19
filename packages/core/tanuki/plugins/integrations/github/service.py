from datetime import timedelta
from typing import override
from urllib.parse import urlencode
from uuid import UUID

from pydantic import AnyHttpUrl, SecretStr, ValidationError

from tanuki.errors.base import HttpError
from tanuki.errors.connection import BotConnectionExistsError, ConnectionExistsError
from tanuki.errors.secret import SecretUnreadableError
from tanuki.lib.events import EventSink
from tanuki.lib.secrets import SecretSeal
from tanuki.models.bot import Bot
from tanuki.plugins.integrations.github.api import NOT_FOUND, GithubApi, GithubConnection
from tanuki.plugins.integrations.github.errors import (
    GithubApiError,
    GithubSetupConflictError,
    GithubSetupError,
    GithubSetupUnavailableError,
    GithubUnreachableError,
    GithubUpstreamError,
)
from tanuki.plugins.integrations.github.events import (
    GithubCommitCreated,
)
from tanuki.plugins.integrations.github.proto import (
    GithubSetupProtocol,
    GithubWriteProtocol,
)
from tanuki.plugins.integrations.github.schema import (
    PLUGIN_NAME,
    GithubAppSetupDetail,
    GithubCommitChanges,
    GithubCommitInput,
    GithubCommitOid,
    GithubCommitRequest,
    GithubCommitResponse,
    GithubCommittableBranch,
    GithubCommitVariables,
    GithubManifest,
    GithubManifestHook,
    GithubRepository,
    GithubSetupState,
    GithubTokenPermissions,
    GithubTokenRequest,
)
from tanuki.proto import BotRegistryProtocol, ConnectionManageProtocol
from tanuki.schema.connection import BotConnectionUpdate, ConnectionCreate, JsonObject

READ = "read"
WRITE = "write"
CALLBACK_PATH = f"/plugins/{PLUGIN_NAME}/apps/callback"
SETUP_LIFETIME = timedelta(hours=1)
APP_NAME_LIMIT = 34
UNPROCESSABLE = 422
NO_RESPONSE = 0
CONVERSION_REJECTED = frozenset({NOT_FOUND, UNPROCESSABLE})
COMMIT_MUTATION = """
mutation($input: CreateCommitOnBranchInput!) {
  createCommitOnBranch(input: $input) { commit { oid url } }
}
"""
APP_PERMISSIONS = {
    "contents": WRITE,
    "pull_requests": WRITE,
    "issues": WRITE,
    "checks": READ,
    "actions": READ,
    "statuses": READ,
    "metadata": READ,
}
READ_PERMISSIONS = GithubTokenPermissions(
    contents=READ, metadata=READ, issues=READ, pull_requests=READ, checks=READ, actions=READ, statuses=READ
)
WRITE_PERMISSIONS = GithubTokenPermissions(contents=WRITE, metadata=READ, issues=WRITE, pull_requests=WRITE)


class GithubService(GithubWriteProtocol):
    def __init__(self, *, api: GithubApi, connection: GithubConnection, bot: Bot, events: EventSink) -> None:
        self.api = api
        self.connection = connection
        self.bot = bot
        self.events = events
        self.owner = connection.settings.owner
        self.allowed = connection.bot_settings.repositories

    @override
    async def read_token(self) -> SecretStr:
        return await self._token(permissions=READ_PERMISSIONS)

    @override
    async def write_token(self) -> SecretStr:
        return await self._token(permissions=WRITE_PERMISSIONS)

    @override
    async def default_branch(self, repository: str) -> str:
        result = await self.api.rest(
            action="read default branch",
            method="GET",
            path=f"/repos/{self.owner}/{repository}",
            token=await self.read_token(),
            model=GithubRepository,
        )
        return result.default_branch

    @override
    async def commit(self, changes: GithubCommitChanges) -> GithubCommitOid:
        target = f"{changes.owner}/{changes.repo}"
        payload = GithubCommitInput(
            branch=GithubCommittableBranch(repository_name_with_owner=target, branch_name=changes.branch),
            expected_head_oid=changes.expected_head_oid,
            message=changes.message,
            file_changes=changes.file_changes,
        )
        response = await self.api.graphql(
            action="create the commit",
            token=await self.write_token(),
            model=GithubCommitResponse,
            body=GithubCommitRequest(query=COMMIT_MUTATION, variables=GithubCommitVariables(input=payload)),
        )
        if response.errors or response.data is None or response.data.create_commit_on_branch is None:
            reason = "; ".join(error.message for error in response.errors) or "no commit came back"
            raise GithubApiError(action="create the commit", status_code=200, reason=reason)

        commit = response.data.create_commit_on_branch.commit
        await self.events.emit(
            event=GithubCommitCreated(
                bot_id=self.bot.id,
                connection_id=self.connection.id,
                repository=target,
                branch=changes.branch,
                sha=commit.oid,
                url=commit.url,
            )
        )
        return commit

    async def _token(self, permissions: GithubTokenPermissions) -> SecretStr:
        return await self.api.installation_token(
            connection=self.connection,
            request=GithubTokenRequest(
                repositories=None if self.allowed is None else sorted(self.allowed), permissions=permissions
            ),
        )


class GithubSetupService(GithubSetupProtocol):
    def __init__(
        self,
        *,
        api: GithubApi,
        connections: ConnectionManageProtocol,
        registry: BotRegistryProtocol,
        secrets: SecretSeal,
        public_url: AnyHttpUrl | None,
        web_url: str,
    ) -> None:
        self.api = api
        self.connections = connections
        self.registry = registry
        self.secrets = secrets
        self.public_url = None if public_url is None else str(public_url).rstrip("/")
        self.web_url = web_url.rstrip("/")

    @override
    async def manifest(self, bot: Bot, owner: str, personal: bool, user_id: UUID) -> GithubAppSetupDetail:
        if self.public_url is None or not self.secrets.available():
            raise GithubSetupUnavailableError

        await self._require_unconnected(bot=bot)

        state = self.secrets.seal(
            value=GithubSetupState(bot_id=bot.id, owner=owner, user_id=user_id).model_dump_json()
        )
        target = "/settings/apps/new" if personal else f"/organizations/{owner}/settings/apps/new"
        return GithubAppSetupDetail(
            form_url=f"{self.web_url}{target}?{urlencode({'state': state})}",
            manifest=GithubManifest(
                name=bot.display_name[:APP_NAME_LIMIT],
                url=self.public_url,
                description=f"{bot.display_name}, a Tanuki bot. {bot.description}"[:500],
                hook_attributes=GithubManifestHook(
                    url=f"{self.public_url}/events/{PLUGIN_NAME}", active=False
                ),
                redirect_url=f"{self.public_url}{CALLBACK_PATH}",
                public=False,
                default_permissions=APP_PERMISSIONS,
                default_events=[],
            ),
        )

    @override
    async def finish(self, state: str, code: str) -> str:
        setup = self._read_state(state=state)
        await self.connections.require_admin(user_id=setup.user_id)
        bot = await self.registry.find_bot(bot_id=setup.bot_id)

        if bot is None:
            raise GithubSetupError(reason="the bot this setup was started for is gone")

        await self._require_unconnected(bot=bot)

        try:
            app = await self.api.convert_manifest(code=code)
        except GithubApiError as error:
            raise _conversion_failed(error=error) from error

        if app.owner.login.lower() != setup.owner.lower():
            raise GithubSetupError(
                reason=f"the app was created under {app.owner.login!r}, not {setup.owner!r}; "
                f"sign in to GitHub as {setup.owner!r} and start again"
            )

        name = connection_name(bot=bot)
        credential: JsonObject = {
            "app_id": app.id,
            "private_key": app.pem.get_secret_value(),
            "slug": app.slug,
        }

        if app.client_id is not None:
            credential["client_id"] = app.client_id

        for field, secret in (("webhook_secret", app.webhook_secret), ("client_secret", app.client_secret)):
            if secret is not None:
                credential[field] = secret.get_secret_value()

        try:
            await self.connections.create_connection(
                draft=ConnectionCreate(
                    plugin=PLUGIN_NAME,
                    name=name,
                    credential=credential,
                    settings={"owner": app.owner.login, "bot_id": str(bot.id)},
                ),
                created_by=setup.user_id,
            )
        except ConnectionExistsError as error:
            raise GithubSetupConflictError(bot=bot.name) from error

        try:
            await self.connections.connect(
                bot=bot,
                plugin=PLUGIN_NAME,
                request=BotConnectionUpdate(connection=name),
                assigned_by=setup.user_id,
            )
        except BotConnectionExistsError as error:
            raise GithubSetupConflictError(bot=bot.name) from error

        return f"{self.web_url}/apps/{app.slug}/installations/new"

    async def _require_unconnected(self, bot: Bot) -> None:
        held = await self.connections.list_bot_connections(bot=bot)

        if any(assignment.plugin == PLUGIN_NAME for assignment in held):
            raise GithubSetupError(
                reason=f"bot {bot.name!r} already has a GitHub connection; remove it first"
            )

        name = connection_name(bot=bot)

        for listed in await self.connections.list_connections():
            if listed.plugin != PLUGIN_NAME:
                continue

            found = await self.connections.read_connection(plugin=PLUGIN_NAME, name=listed.name)

            if listed.name == name or found.settings.get("bot_id") == str(bot.id):
                raise GithubSetupError(
                    reason=f"connection {listed.name!r} from an earlier setup still exists; assign it to "
                    "the bot again, or delete it and its App on GitHub before starting over"
                )

    def _read_state(self, state: str) -> GithubSetupState:
        try:
            return GithubSetupState.model_validate_json(
                self.secrets.open(sealed=state, max_age=SETUP_LIFETIME)
            )
        except (SecretUnreadableError, ValidationError) as error:
            raise GithubSetupError(reason="the setup link is invalid or has expired") from error


def connection_name(bot: Bot) -> str:
    return bot.name.replace("_", "-")


def _conversion_failed(error: GithubApiError) -> HttpError:
    if error.status_code in CONVERSION_REJECTED:
        return GithubSetupError(
            reason="GitHub wouldn't exchange this setup code; it has expired or was already used, "
            "so start the setup again"
        )

    return GithubUnreachableError() if error.status_code == NO_RESPONSE else GithubUpstreamError()
