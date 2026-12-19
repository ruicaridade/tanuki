import asyncio
import base64
import re
import shlex
from datetime import timedelta
from typing import override
from urllib.parse import urlencode, urlsplit
from uuid import UUID, uuid4

from pydantic import AnyHttpUrl, SecretStr, ValidationError

from tanuki.errors.base import HttpError
from tanuki.errors.connection import BotConnectionExistsError, ConnectionExistsError
from tanuki.errors.secret import SecretUnreadableError
from tanuki.lib.events import EventSink
from tanuki.lib.secrets import SecretSeal
from tanuki.models.bot import Bot
from tanuki.plugins.integrations.github.api import NOT_FOUND, GithubApi, GithubConnection
from tanuki.plugins.integrations.github.checkout import GithubCheckout, open_checkout
from tanuki.plugins.integrations.github.errors import (
    GithubApiError,
    GithubApprovalNotAllowedError,
    GithubBranchMovedError,
    GithubBranchNotAllowedError,
    GithubRepositoryNotAllowedError,
    GithubSetupConflictError,
    GithubSetupError,
    GithubSetupUnavailableError,
    GithubUnreachableError,
    GithubUpstreamError,
    GithubWorkspaceError,
)
from tanuki.plugins.integrations.github.events import (
    GithubCommentCreated,
    GithubCommitCreated,
    GithubPullRequestOpened,
    GithubReviewSubmitted,
)
from tanuki.plugins.integrations.github.proto import (
    GithubCloneProtocol,
    GithubSetupProtocol,
    GithubWriteProtocol,
)
from tanuki.plugins.integrations.github.schema import (
    PLUGIN_NAME,
    GithubAppSetupDetail,
    GithubCloneDetail,
    GithubComment,
    GithubCommentCreate,
    GithubCommentDetail,
    GithubCommentPost,
    GithubCommitChanges,
    GithubCommitDetail,
    GithubCommitInput,
    GithubCommitMessage,
    GithubCommitRequest,
    GithubCommitResponse,
    GithubCommittableBranch,
    GithubCommitVariables,
    GithubFileAddition,
    GithubFileChanges,
    GithubFileDeletion,
    GithubManifest,
    GithubManifestHook,
    GithubPullRequest,
    GithubPullRequestCreate,
    GithubPullRequestDetail,
    GithubPullRequestOpen,
    GithubPullRequestReview,
    GithubReference,
    GithubReferenceCreate,
    GithubRepository,
    GithubReview,
    GithubReviewCreate,
    GithubReviewDetail,
    GithubReviewEvent,
    GithubSetupState,
    GithubTokenPermissions,
    GithubTokenRequest,
)
from tanuki.proto import BotRegistryProtocol, ConnectionManageProtocol, WorkspaceFiles
from tanuki.schema.connection import BotConnectionUpdate, ConnectionCreate, JsonObject

READ = "read"
WRITE = "write"
CLONE_VARIABLE = "GITHUB_CLONE_TOKEN"
CLONE_SCRIPT = f"""import os, sys
from dulwich import porcelain

try:
    porcelain.clone(
        source=sys.argv[1],
        target=sys.argv[2],
        branch=sys.argv[3] or None,
        depth=1,
        errstream=open(os.devnull, "wb"),
        username="x-access-token",
        password=os.environ["{CLONE_VARIABLE}"],
    )
except Exception as error:
    raise SystemExit(f"clone failed: {{error}}")
"""
CALLBACK_PATH = f"/plugins/{PLUGIN_NAME}/apps/callback"
SETUP_LIFETIME = timedelta(hours=1)
APP_NAME_LIMIT = 34
UNPROCESSABLE = 422
NO_RESPONSE = 0
CONVERSION_REJECTED = frozenset({NOT_FOUND, UNPROCESSABLE})
DIRECTORY_LIMIT = 48
DIRECTORY_SUFFIX = 8
UNSAFE_DIRECTORY = re.compile(r"[^A-Za-z0-9._-]+")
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
CLONE_PERMISSIONS = GithubTokenPermissions(contents=READ, metadata=READ)


class GithubService(GithubWriteProtocol, GithubCloneProtocol):
    def __init__(
        self, *, api: GithubApi, connection: GithubConnection, bot: Bot, events: EventSink, web_url: str
    ) -> None:
        self.api = api
        self.connection = connection
        self.bot = bot
        self.events = events
        self.web_url = web_url.rstrip("/")
        self.owner = connection.settings.owner
        self.allowed = connection.bot_settings.repositories
        self.prefix = connection.bot_settings.branch_prefix or f"{bot.name}/"
        self.committing = asyncio.Lock()

    async def read_token(self) -> SecretStr:
        return await self._token(permissions=READ_PERMISSIONS)

    async def clone_token(self) -> SecretStr:
        return await self._token(permissions=CLONE_PERMISSIONS)

    @override
    def clone(self, repository: str, branch: str | None) -> GithubCloneDetail:
        self._require_repository(repository=repository)

        host = urlsplit(self.web_url).netloc
        url = f"https://{host}/{self.owner}/{repository}.git"
        directory = _clone_directory(repository=repository, branch=branch)
        command = " && ".join(
            (
                "pip install --quiet dulwich",
                f"python -c {shlex.quote(CLONE_SCRIPT)} {shlex.quote(url)} {shlex.quote(directory)} "
                f"{shlex.quote(branch or '')}",
            )
        )
        return GithubCloneDetail(command=command, directory=directory)

    @override
    async def commit(
        self, changes: GithubCommitChanges, workspace: WorkspaceFiles | None
    ) -> GithubCommitDetail:
        async with self.committing:
            return await self._commit(changes=changes, workspace=workspace)

    async def _commit(
        self, changes: GithubCommitChanges, workspace: WorkspaceFiles | None
    ) -> GithubCommitDetail:
        self._require_repository(repository=changes.repository)
        self._require_prefix(branch=changes.branch)

        if workspace is None:
            raise GithubWorkspaceError("you have no workspace to commit files from")

        if not changes.files and not changes.deletions:
            raise GithubWorkspaceError("name at least one file to commit or delete")

        for path in (*changes.files, *changes.deletions):
            _require_path(path=path)

        token = await self._token(permissions=WRITE_PERMISSIONS)
        repository = await self._repository(name=changes.repository, token=token)

        if changes.branch == repository.default_branch:
            raise GithubBranchNotAllowedError(branch=changes.branch, reason="it's the default branch")

        checkout = await open_checkout(workspace=workspace, directory=changes.directory)
        revision = await checkout.revision(branch=changes.branch)
        additions = await _read_files(checkout=checkout, paths=changes.files)
        head = await self._head(repository=changes.repository, branch=changes.branch, token=token)

        if head is None:
            await self._start_branch(
                repository=changes.repository, branch=changes.branch, sha=revision, token=token
            )
        elif head != revision:
            raise GithubBranchMovedError(branch=changes.branch, head=head, revision=revision)

        headline, _, body = changes.message.strip().partition("\n")
        response = await self.api.graphql(
            action="create the commit",
            token=token,
            model=GithubCommitResponse,
            body=GithubCommitRequest(
                query=COMMIT_MUTATION,
                variables=GithubCommitVariables(
                    input=GithubCommitInput(
                        branch=GithubCommittableBranch(
                            repository_name_with_owner=f"{self.owner}/{changes.repository}",
                            branch_name=changes.branch,
                        ),
                        message=GithubCommitMessage(headline=headline.strip(), body=body.strip()),
                        expected_head_oid=revision,
                        file_changes=GithubFileChanges(
                            additions=additions,
                            deletions=[GithubFileDeletion(path=path) for path in changes.deletions],
                        ),
                    )
                ),
            ),
        )

        if response.errors or response.data is None or response.data.create_commit_on_branch is None:
            reason = "; ".join(error.message for error in response.errors) or "no commit came back"
            raise GithubApiError(action="create the commit", status_code=200, reason=reason)

        commit = response.data.create_commit_on_branch.commit
        await checkout.record(branch=changes.branch, oid=commit.oid)
        await self.events.emit(
            event=GithubCommitCreated(
                bot_id=self.bot.id,
                connection_id=self.connection.id,
                repository=f"{self.owner}/{changes.repository}",
                branch=changes.branch,
                sha=commit.oid,
                url=commit.url,
            )
        )
        return GithubCommitDetail(
            repository=f"{self.owner}/{changes.repository}",
            branch=changes.branch,
            sha=commit.oid,
            url=commit.url,
        )

    @override
    async def open_pull_request(self, request: GithubPullRequestOpen) -> GithubPullRequestDetail:
        self._require_repository(repository=request.repository)
        self._require_prefix(branch=request.head)

        token = await self._token(permissions=WRITE_PERMISSIONS)
        base = request.base or (await self._repository(name=request.repository, token=token)).default_branch
        draft = request.draft or self.connection.bot_settings.draft_only
        opened = await self.api.rest(
            action="open the pull request",
            method="POST",
            path=f"/repos/{self.owner}/{request.repository}/pulls",
            token=token,
            model=GithubPullRequest,
            body=GithubPullRequestCreate(
                title=request.title, body=request.body, head=request.head, base=base, draft=draft
            ),
        )

        await self.events.emit(
            event=GithubPullRequestOpened(
                bot_id=self.bot.id,
                connection_id=self.connection.id,
                repository=f"{self.owner}/{request.repository}",
                number=opened.number,
                head=request.head,
                base=base,
                draft=opened.draft,
                url=opened.html_url,
            )
        )
        return GithubPullRequestDetail(
            repository=f"{self.owner}/{request.repository}",
            number=opened.number,
            url=opened.html_url,
            draft=opened.draft,
        )

    @override
    async def review(self, request: GithubPullRequestReview) -> GithubReviewDetail:
        self._require_repository(repository=request.repository)

        if request.event is GithubReviewEvent.APPROVE and not self.connection.bot_settings.approvals:
            raise GithubApprovalNotAllowedError

        token = await self._token(permissions=WRITE_PERMISSIONS)
        review = await self.api.rest(
            action="submit the review",
            method="POST",
            path=f"/repos/{self.owner}/{request.repository}/pulls/{request.number}/reviews",
            token=token,
            model=GithubReview,
            body=GithubReviewCreate(
                commit_id=request.commit, event=request.event, body=request.body, comments=request.comments
            ),
        )

        await self.events.emit(
            event=GithubReviewSubmitted(
                bot_id=self.bot.id,
                connection_id=self.connection.id,
                repository=f"{self.owner}/{request.repository}",
                number=request.number,
                review_id=review.id,
                state=review.state,
                url=review.html_url,
            )
        )
        return GithubReviewDetail(
            repository=f"{self.owner}/{request.repository}",
            number=request.number,
            url=review.html_url,
            state=review.state,
        )

    @override
    async def comment(self, request: GithubCommentPost) -> GithubCommentDetail:
        self._require_repository(repository=request.repository)

        token = await self._token(permissions=WRITE_PERMISSIONS)
        comment = await self.api.rest(
            action="post the comment",
            method="POST",
            path=f"/repos/{self.owner}/{request.repository}/issues/{request.number}/comments",
            token=token,
            model=GithubComment,
            body=GithubCommentCreate(body=request.body),
        )

        await self.events.emit(
            event=GithubCommentCreated(
                bot_id=self.bot.id,
                connection_id=self.connection.id,
                repository=f"{self.owner}/{request.repository}",
                number=request.number,
                comment_id=comment.id,
                url=comment.html_url,
            )
        )
        return GithubCommentDetail(
            repository=f"{self.owner}/{request.repository}", number=request.number, url=comment.html_url
        )

    async def _token(self, permissions: GithubTokenPermissions) -> SecretStr:
        return await self.api.installation_token(
            connection=self.connection,
            request=GithubTokenRequest(
                repositories=None if self.allowed is None else sorted(self.allowed), permissions=permissions
            ),
        )

    async def _repository(self, name: str, token: SecretStr) -> GithubRepository:
        return await self.api.rest(
            action=f"read {self.owner}/{name}",
            method="GET",
            path=f"/repos/{self.owner}/{name}",
            token=token,
            model=GithubRepository,
        )

    async def _head(self, repository: str, branch: str, token: SecretStr) -> str | None:
        try:
            reference = await self.api.rest(
                action=f"read branch {branch}",
                method="GET",
                path=f"/repos/{self.owner}/{repository}/git/ref/heads/{branch}",
                token=token,
                model=GithubReference,
            )
        except GithubApiError as error:
            if error.status_code == NOT_FOUND:
                return None
            raise

        return reference.object.sha

    async def _start_branch(self, repository: str, branch: str, sha: str, token: SecretStr) -> None:
        await self.api.rest(
            action=f"create branch {branch} at {sha}",
            method="POST",
            path=f"/repos/{self.owner}/{repository}/git/refs",
            token=token,
            model=GithubReference,
            body=GithubReferenceCreate(ref=f"refs/heads/{branch}", sha=sha),
        )

    def _require_repository(self, repository: str) -> None:
        if self.allowed is not None and repository not in self.allowed:
            raise GithubRepositoryNotAllowedError(repository=repository, allowed=self.allowed)

    def _require_prefix(self, branch: str) -> None:
        if not branch.startswith(self.prefix) or branch == self.prefix:
            raise GithubBranchNotAllowedError(
                branch=branch, reason=f"your branches must start with {self.prefix!r}"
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


def _clone_directory(repository: str, branch: str | None) -> str:
    stem = repository if branch is None else f"{repository}-{branch}"
    safe = UNSAFE_DIRECTORY.sub("-", stem).strip("-.") or "repository"

    return f"{safe[:DIRECTORY_LIMIT]}-{uuid4().hex[:DIRECTORY_SUFFIX]}"


def _require_path(path: str) -> None:
    if any(part in ("", ".", "..") for part in path.split("/")):
        raise GithubWorkspaceError(f"{path!r} isn't a plain path inside the repository")


async def _read_files(checkout: GithubCheckout, paths: list[str]) -> list[GithubFileAddition]:
    return [
        GithubFileAddition(path=path, contents=base64.b64encode(await checkout.read(path=path)).decode())
        for path in paths
    ]
