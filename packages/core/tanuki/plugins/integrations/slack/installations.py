from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.secrets import SecretSeal
from tanuki.plugins.integrations.slack import queries as slack
from tanuki.plugins.integrations.slack.errors import (
    SlackApiCallError,
    SlackAppMissingError,
)
from tanuki.plugins.integrations.slack.models import SlackApp


class SlackInstallations:
    def __init__(
        self,
        *,
        db: AsyncSession,
        secrets: SecretSeal,
    ) -> None:
        self.db = db
        self.secrets = secrets

    async def find(self, bot_id: UUID, team_id: str) -> SlackApp | None:
        if not await slack.exists_bot_slack_app(db=self.db, bot_id=bot_id, team_id=team_id):
            return None

        return await slack.get_bot_slack_app(db=self.db, bot_id=bot_id, team_id=team_id)

    async def require(self, bot_id: UUID, team_id: str) -> SlackApp:
        slack_app = await self.find(bot_id=bot_id, team_id=team_id)

        if slack_app is None or slack_app.bot_token_sealed is None:
            raise SlackAppMissingError(team_id=team_id)

        return slack_app

    def token(self, slack_app: SlackApp) -> str:
        if slack_app.bot_token_sealed is None:
            raise SlackApiCallError(reason="the bot's Slack app isn't installed")

        return self.secrets.open(sealed=slack_app.bot_token_sealed)
