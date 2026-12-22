import logging
from pathlib import Path
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.events import EventStore
from tanuki.lib.prompts import render, template_environment
from tanuki.models.bot import Bot
from tanuki.plugins.integrations.slack import queries as slack
from tanuki.plugins.integrations.slack.api import SlackApiService
from tanuki.plugins.integrations.slack.defaults import CHANNEL_FIELD, TEAM_FIELD
from tanuki.plugins.integrations.slack.errors import SlackApiCallError
from tanuki.plugins.integrations.slack.events import (
    PLUGIN_NAME,
    SlackMessageReceived,
    member_identity,
)
from tanuki.plugins.integrations.slack.files import describe_size
from tanuki.plugins.integrations.slack.installations import SlackInstallations
from tanuki.plugins.integrations.slack.models import SlackApp
from tanuki.plugins.integrations.slack.schema import SlackThreadExcerpt
from tanuki.proto import TurnHistoryProtocol
from tanuki.queries import user as users
from tanuki.schema.access import TurnInitiator
from tanuki.schema.identity import VerifiedIdentity
from tanuki.schema.subscription import (
    SubscriptionFilter,
    SubscriptionOperator,
)
from tanuki.schema.turn import TurnInput

THREAD_LIMIT = 30

templates = template_environment(directory=Path(__file__).resolve().parent / "prompts")
CONTEXT_TEMPLATE = templates.get_template("context.md.j2")
MESSAGE_TEMPLATE = templates.get_template("message.md.j2")

logger = logging.getLogger(__name__)


class SlackConversations:
    def __init__(
        self,
        *,
        db: AsyncSession,
        api: SlackApiService,
        installations: SlackInstallations,
        store: EventStore,
        history: TurnHistoryProtocol,
    ) -> None:
        self.db = db
        self.api = api
        self.installations = installations
        self.store = store
        self.history = history

    async def compose_turn(self, message: SlackMessageReceived, bot: Bot) -> TurnInput:
        slack_app = await self.installations.require(bot_id=bot.id, team_id=message.team_id)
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

        slack_app = await self.installations.find(bot_id=bot.id, team_id=team_id)

        if slack_app is None:
            return f"you have no Slack app installed in workspace {team_id}"

        try:
            await self.api.read_history(
                token=self.installations.token(slack_app=slack_app), channel=channel_id
            )
        except SlackApiCallError as error:
            return f"you can't read channel {channel_id}: {error.reason}"

        return None

    async def _read_thread(self, slack_app: SlackApp, message: SlackMessageReceived) -> SlackThreadExcerpt:
        if not message.is_thread_reply or message.thread_ts is None:
            return SlackThreadExcerpt(messages=[], omitted=0)

        seen = await self._last_seen(bot_id=slack_app.bot_id, message=message)

        try:
            replies = await self.api.list_replies(
                token=self.installations.token(slack_app=slack_app),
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
                token=self.installations.token(slack_app=reader), user_id=message.user_id
            )
        except SlackApiCallError as error:
            logger.warning("slack member lookup failed", extra={"reason": error.reason})
            return None

        if member.user.is_bot or member.user.deleted:
            return None

        return member.user.profile.email
