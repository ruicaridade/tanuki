from datetime import UTC, datetime, timedelta

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventSink
from tanuki.lib.secrets import SecretSeal
from tanuki.plugins.integrations.slack import queries as slack
from tanuki.plugins.integrations.slack.api import SlackApiService
from tanuki.plugins.integrations.slack.errors import (
    SlackApiCallError,
    SlackGrantError,
    SlackTeamRequiredError,
    SlackWorkspaceNotFoundError,
)
from tanuki.plugins.integrations.slack.events import (
    SlackMessageReceived,
    SlackWorkspaceConnected,
    SlackWorkspaceRemovalRequested,
)
from tanuki.plugins.integrations.slack.models import SlackWorkspace
from tanuki.plugins.integrations.slack.schema import (
    SlackTokenRotation,
    SlackWorkspaceCreate,
)
from tanuki.plugins.integrations.slack.setup import SlackSetup
from tanuki.schema.events.base import Event

CONFIG_TOKEN_MARGIN = timedelta(minutes=5)


class SlackWorkspaces:
    def __init__(
        self,
        *,
        db: AsyncSession,
        api: SlackApiService,
        secrets: SecretSeal,
        setup: SlackSetup,
        events: EventSink,
    ) -> None:
        self.db = db
        self.api = api
        self.secrets = secrets
        self.setup = setup
        self.events = events

    async def grant(self, grant: SlackWorkspaceCreate) -> SlackWorkspace:
        self.setup.require_configured()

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

    async def list_all(self) -> list[SlackWorkspace]:
        return list(await slack.list_slack_workspaces(db=self.db))

    async def get(self, team_id: str) -> SlackWorkspace:
        if not await slack.exists_slack_workspace(db=self.db, team_id=team_id):
            raise SlackWorkspaceNotFoundError(team_id=team_id)

        return await slack.get_slack_workspace(db=self.db, team_id=team_id)

    async def request_removal(self, team_id: str) -> None:
        workspace = await self.get(team_id=team_id)
        await self.events.emit(event=SlackWorkspaceRemovalRequested(team_id=workspace.team_id))

    async def choose_team(self, team_id: str | None, origin: Event | None) -> str:
        if team_id is not None:
            return team_id

        if isinstance(origin, SlackMessageReceived):
            return origin.team_id

        workspaces = await self.list_all()

        if len(workspaces) != 1:
            raise SlackTeamRequiredError(workspaces=len(workspaces))

        return workspaces[0].team_id

    async def config_token(self, workspace: SlackWorkspace) -> str:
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
