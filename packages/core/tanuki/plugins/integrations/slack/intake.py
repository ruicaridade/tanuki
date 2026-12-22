import re

from pydantic import ValidationError
from slack_sdk.signature import SignatureVerifier
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.secret import SecretUnreadableError
from tanuki.lib.engine.events import EventStore
from tanuki.lib.secrets import SecretSeal
from tanuki.plugins.integrations.slack import queries as slack
from tanuki.plugins.integrations.slack.errors import (
    SlackEventError,
    SlackSignatureError,
)
from tanuki.plugins.integrations.slack.events import (
    DIRECT_CHANNEL,
    SlackAppUninstalled,
    SlackMessagePosted,
    SlackMessageReceived,
    SlackReactionChanged,
    SlackUninstallReason,
    mentioned_users,
    message_key,
)
from tanuki.plugins.integrations.slack.files import read_attachments
from tanuki.plugins.integrations.slack.models import SlackApp
from tanuki.plugins.integrations.slack.schema import (
    SLACK_ENVELOPE,
    SlackEnvelope,
    SlackEventCallback,
    SlackUrlVerification,
)
from tanuki.schema.events.base import Event

SIGNATURE_TIMESTAMP = re.compile(r"[0-9]{1,12}")
SIGNATURE_FORMAT = re.compile(r"v0=[0-9a-f]{64}")
MESSAGE_EVENT = "message"
MESSAGE_SUBTYPES = (None, "thread_broadcast", "file_share")


class SlackIntake:
    def __init__(
        self,
        *,
        db: AsyncSession,
        secrets: SecretSeal,
        store: EventStore,
        hop_limit: int,
    ) -> None:
        self.db = db
        self.secrets = secrets
        self.store = store
        self.hop_limit = hop_limit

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

    async def read_callback(self, callback: SlackEventCallback) -> Event | None:
        if callback.event.type in tuple(SlackUninstallReason):
            return await self._read_uninstall(callback=callback)

        if callback.event.type in ("reaction_added", "reaction_removed"):
            return await self._read_reaction(callback=callback)

        return await self._read_message(callback=callback)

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
