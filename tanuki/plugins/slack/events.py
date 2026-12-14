import re
from datetime import UTC, datetime
from enum import StrEnum
from typing import Annotated, ClassVar, override
from uuid import UUID

from pydantic import Field

from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR, private_memory_actor
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.base import Schema
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.workflow import WorkflowReceipt, WorkflowResult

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


class SlackMessagePosted(WorkflowReceipt):
    type: ClassVar[str] = "slack.message.posted"
    team_id: str
    channel_id: str
    ts: str
    thread_ts: str | None

    @override
    def workflow_result(self) -> WorkflowResult:
        return WorkflowResult(
            text="Slack message posted.",
            data={
                "team_id": self.team_id,
                "channel_id": self.channel_id,
                "ts": self.ts,
                "thread_ts": self.thread_ts,
            },
        )


class SlackMessageRequested(Event):
    type: ClassVar[str] = "slack.message.requested"

    bot_id: UUID
    team_id: str
    channel_id: str
    thread_ts: str | None
    text: str
    initiator_user_id: UUID | None = None


class SlackFileShared(Event):
    type: ClassVar[str] = "slack.file.shared"

    bot_id: UUID
    team_id: str
    channel_id: str
    thread_ts: str | None
    file_id: str
    name: str
    size: int


class SlackAppInstalled(Event):
    type: ClassVar[str] = "slack.app.installed"

    bot_id: UUID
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


class SlackAppRequested(Event):
    type: ClassVar[str] = "slack.app.requested"

    bot_id: UUID
    team_id: str
    slack_app_id: UUID
    reply: SlackReply | None


class SlackAvatarPreviewRequested(Event):
    type: ClassVar[str] = "slack.avatar_preview.requested"

    bot_id: UUID
    team_id: str
    channel_id: str
    thread_ts: str | None
    title: str
    avatar: BotAvatar


class SlackWorkspaceRemovalRequested(Event):
    type: ClassVar[str] = "slack.workspace_removal.requested"

    team_id: str


class SlackAppCreated(Event):
    type: ClassVar[str] = "slack.app.created"

    bot_id: UUID
    team_id: str
    app_id: str


class SlackAppFailed(Event):
    type: ClassVar[str] = "slack.app.failed"

    bot_id: UUID
    team_id: str
    reason: str


class SlackAppUninstalled(Event):
    type: ClassVar[str] = "slack.app.uninstalled"

    bot_id: UUID
    team_id: str
    app_id: str
    reason: SlackUninstallReason


class SlackAppDeleted(Event):
    type: ClassVar[str] = "slack.app.deleted"

    bot_id: UUID
    team_id: str
    app_id: str | None


class SlackWorkspaceConnected(Event):
    type: ClassVar[str] = "slack.workspace.connected"

    team_id: str
    user_id: str


class SlackWorkspaceRemoved(Event):
    type: ClassVar[str] = "slack.workspace.removed"

    team_id: str


class SlackTypingExpired(Event):
    type: ClassVar[str] = "slack.typing.expired"

    request_id: UUID
    bot_id: UUID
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
