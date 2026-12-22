import re
from datetime import UTC, datetime
from enum import StrEnum
from typing import Annotated, ClassVar, override
from uuid import UUID

from pydantic import Field

from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR, private_memory_actor
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.base import Schema
from tanuki.schema.events.base import BotEvent, Conversational, Event, ReplyReaction
from tanuki.schema.workflow import WorkflowField, WorkflowReceiptMixin

PLUGIN_NAME = "slack"
DIRECT_CHANNEL = "im"
PUBLIC_CHANNEL = "channel"
MENTION_PATTERN = re.compile(r"<@([UW][A-Z0-9]+)(?:\|[^>]*)?>")


class SlackAttachment(Schema):
    file_id: str
    name: str
    mimetype: str | None
    size: int | None
    url: str | None
    path: str | None
    skipped: str | None
    lookup: bool = False


class SlackMessageReceived(Conversational):
    type: ClassVar[str] = "slack.message.received"
    store_unmatched: ClassVar[bool] = False

    team_id: str
    channel_id: str
    channel_type: str | None
    ts: str
    thread_ts: str | None
    user_id: str | None
    author_is_bot: bool
    posted_by_bot_id: UUID | None
    direct_to_user_id: str | None
    mentioned_user_ids: list[str]
    is_thread_reply: bool
    text: str
    files: Annotated[list[SlackAttachment], Field(default_factory=list)]

    @property
    def thread_root(self) -> str | None:
        return self.thread_ts or (None if self.channel_type == DIRECT_CHANNEL else self.ts)

    @property
    @override
    def conversation_key(self) -> str:
        return ":".join((PLUGIN_NAME, self.team_id, self.channel_id, self.thread_root or self.direct_day))

    @property
    def direct_day(self) -> str:
        return datetime.fromtimestamp(float(self.ts), tz=UTC).date().isoformat()

    @property
    @override
    def actor_id(self) -> str:
        return f"slack-{self.team_id}-{self.user_id or 'unknown'}"

    @property
    @override
    def memory_actor_id(self) -> str:
        if self.channel_type == PUBLIC_CHANNEL:
            return PUBLIC_MEMORY_ACTOR

        return private_memory_actor(PLUGIN_NAME, self.team_id, self.channel_id)

    @property
    @override
    def author_bot_id(self) -> UUID | None:
        return self.posted_by_bot_id


class SlackReactionChanged(ReplyReaction):
    type: ClassVar[str] = "slack.reaction.changed"


class SlackMessagePosted(Event, WorkflowReceiptMixin):
    type: ClassVar[str] = "slack.message.posted"
    workflow_text: ClassVar[str] = "Slack message posted."

    team_id: Annotated[str, WorkflowField.DATA]
    channel_id: Annotated[str, WorkflowField.DATA]
    ts: Annotated[str, WorkflowField.DATA]
    thread_ts: Annotated[str | None, WorkflowField.DATA]


class SlackMessageRequested(BotEvent):
    type: ClassVar[str] = "slack.message.requested"

    team_id: str
    channel_id: str
    thread_ts: str | None
    text: str
    initiator_user_id: UUID | None = None


class SlackMessageFailed(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "slack.message.failed"
    trigger_fields: ClassVar[tuple[str, ...]] = ("team_id", "channel_id", "uncertain")

    team_id: str
    channel_id: str
    thread_ts: str | None
    uncertain: bool


class SlackFileShared(BotEvent):
    type: ClassVar[str] = "slack.file.shared"

    team_id: str
    channel_id: str
    thread_ts: str | None
    file_id: str
    name: str
    size: int


class SlackAppInstalled(BotEvent):
    type: ClassVar[str] = "slack.app.installed"

    team_id: str
    bot_user_id: str


class SlackUninstallReason(StrEnum):
    APP_UNINSTALLED = "app_uninstalled"
    TOKENS_REVOKED = "tokens_revoked"


class SlackReply(Schema):
    bot_id: UUID
    team_id: str
    channel_id: str
    thread_ts: str | None
    initiator_user_id: UUID | None


class SlackAppRequested(BotEvent):
    type: ClassVar[str] = "slack.app.requested"

    team_id: str
    slack_app_id: UUID
    reply: SlackReply | None


class SlackAvatarPreviewRequested(BotEvent):
    type: ClassVar[str] = "slack.avatar_preview.requested"

    team_id: str
    channel_id: str
    thread_ts: str | None
    title: str
    avatar: BotAvatar


class SlackWorkspaceRemovalRequested(Event):
    type: ClassVar[str] = "slack.workspace_removal.requested"

    team_id: str


class SlackAppCreated(BotEvent):
    type: ClassVar[str] = "slack.app.created"

    team_id: str
    app_id: str


class SlackAppFailed(BotEvent):
    type: ClassVar[str] = "slack.app.failed"

    team_id: str
    reason: str


class SlackAppUninstalled(BotEvent):
    type: ClassVar[str] = "slack.app.uninstalled"

    team_id: str
    app_id: str
    reason: SlackUninstallReason


class SlackAppDeleted(BotEvent):
    type: ClassVar[str] = "slack.app.deleted"

    team_id: str
    app_id: str | None


class SlackWorkspaceConnected(Event):
    type: ClassVar[str] = "slack.workspace.connected"

    team_id: str
    user_id: str


class SlackWorkspaceRemoved(Event):
    type: ClassVar[str] = "slack.workspace.removed"

    team_id: str


class SlackTypingExpired(BotEvent):
    type: ClassVar[str] = "slack.typing.expired"

    request_id: UUID
    team_id: str
    channel_id: str
    thread_ts: str
    refreshes: int


def member_identity(team_id: str, user_id: str) -> str:
    return f"{team_id}:{user_id}"


def message_key(event_type: str, team_id: str, channel_id: str, ts: str) -> str:
    return f"{event_type}:{team_id}:{channel_id}:{ts}"


def mentioned_users(text: str) -> list[str]:
    return list(dict.fromkeys(MENTION_PATTERN.findall(text)))
