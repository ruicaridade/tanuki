from enum import StrEnum
from typing import Annotated, ClassVar
from uuid import UUID

from pydantic import Field

from tanuki.schema.access import BotAccessLevel
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.conversation import Conversation
from tanuki.schema.events.base import BotEvent
from tanuki.schema.turn import TurnReply, TurnUsage


class TurnDelivery(StrEnum):
    ORIGIN = "origin"
    NONE = "none"


class TurnSkipReason(StrEnum):
    HOP_LIMIT = "hop_limit"
    BOT_MISSING = "bot_missing"
    ACCESS_DENIED = "access_denied"
    ANSWERED = "answered"


class ToolOutcome(StrEnum):
    COMPLETED = "completed"
    FAILED = "failed"
    REFUSED = "refused"


class BotCreated(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("name",)

    name: str


class BotUpdated(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.updated"
    trigger_fields: ClassVar[tuple[str, ...]] = ("name",)

    name: str


class BotAvatarChanged(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.avatar.changed"
    trigger_fields: ClassVar[tuple[str, ...]] = ("name",)

    name: str
    avatar: BotAvatar


class BotDeleted(BotEvent):
    type: ClassVar[str] = "bot.deleted"
    trigger_fields: ClassVar[tuple[str, ...]] = ("name",)

    name: str


class BotAccessGranted(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.access.granted"
    trigger_fields: ClassVar[tuple[str, ...]] = ("level", "previous_level")

    user_id: UUID
    email: str
    level: BotAccessLevel
    previous_level: BotAccessLevel | None
    granted_by: UUID | None


class BotAccessRevoked(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.access.revoked"
    trigger_fields: ClassVar[tuple[str, ...]] = ("level",)

    user_id: UUID
    email: str
    level: BotAccessLevel
    revoked_by: UUID | None


class BotSubscriptionCreated(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.subscription.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("event_type",)

    subscription_id: UUID
    event_type: str
    created_by: str
    created_by_user_id: UUID | None


class BotSubscriptionDeleted(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.subscription.deleted"
    trigger_fields: ClassVar[tuple[str, ...]] = ("event_type",)

    subscription_id: UUID
    event_type: str
    deleted_by: str
    deleted_by_user_id: UUID | None


class BotConnectionAssigned(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.connection.assigned"
    trigger_fields: ClassVar[tuple[str, ...]] = ("plugin",)

    plugin: str
    connection_id: UUID
    connection_name: str
    previous_connection_id: UUID | None
    assigned_by: UUID | None


class BotConnectionUnassigned(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.connection.unassigned"
    trigger_fields: ClassVar[tuple[str, ...]] = ("plugin",)

    plugin: str
    connection_id: UUID
    connection_name: str
    unassigned_by: UUID | None


class BotSkillUpdated(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.skill.updated"
    trigger_fields: ClassVar[tuple[str, ...]] = ("skill", "replaced")

    skill: str
    paths: list[str]
    replaced: bool
    updated_by: UUID | None


class BotSkillDeleted(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.skill.deleted"
    trigger_fields: ClassVar[tuple[str, ...]] = ("skill",)

    skill: str
    deleted_by: UUID | None


def turn_partition(bot_id: UUID, conversation_key: str) -> str:
    return f"{bot_id}:{conversation_key}"


class BotTurnEvent(BotEvent):
    activity: ClassVar[bool] = True
    trigger_fields: ClassVar[tuple[str, ...]] = ("origin_plugin", "delivery")
    origin_event_id: UUID
    origin_plugin: str | None
    conversation_key: str
    delivery: TurnDelivery
    initiator_user_id: UUID | None = None

    def undelivered(self, uncertain: bool) -> BotReplyFailed:
        return BotReplyFailed(
            bot_id=self.bot_id,
            origin_event_id=self.origin_event_id,
            origin_plugin=self.origin_plugin,
            conversation_key=self.conversation_key,
            delivery=self.delivery,
            initiator_user_id=self.initiator_user_id,
            uncertain=uncertain,
        )


class BotTurnRequested(BotTurnEvent):
    type: ClassVar[str] = "bot.turn.requested"
    background: bool = False
    isolated: bool = False

    subscription_id: UUID | None
    actor_id: str
    memory_actor_id: str
    instruction: str | None

    @property
    def partition(self) -> str:
        if self.isolated:
            return f"isolated:{self.bot_id}"

        return turn_partition(bot_id=self.bot_id, conversation_key=self.conversation_key)

    def continues(self, running: BotTurnRequested) -> bool:
        return (
            self.memory_actor_id == running.memory_actor_id
            and self.origin_plugin == running.origin_plugin
            and self.delivery == running.delivery
            and self.instruction == running.instruction
        )

    def completed(self, reply: TurnReply, speaker_user_id: UUID | None, hops: int) -> BotTurnCompleted:
        return BotTurnCompleted(
            key=f"{BotTurnCompleted.type}:{self.id}",
            causation_id=self.id,
            correlation_id=self.chain_id,
            bot_id=self.bot_id,
            origin_event_id=self.origin_event_id,
            origin_plugin=self.origin_plugin,
            conversation_key=self.conversation_key,
            delivery=self.delivery,
            initiator_user_id=speaker_user_id,
            text=reply.text,
            silent=reply.silent,
            usage=reply.usage,
            hops=hops,
        )

    def skipped(self, reason: TurnSkipReason, answered_by: UUID | None = None) -> BotTurnSkipped:
        return BotTurnSkipped(
            causation_id=self.id,
            correlation_id=self.chain_id,
            bot_id=self.bot_id,
            origin_event_id=self.origin_event_id,
            origin_plugin=self.origin_plugin,
            conversation_key=self.conversation_key,
            delivery=self.delivery,
            initiator_user_id=self.initiator_user_id,
            reason=reason,
            answered_by=answered_by,
        )

    def failed(
        self, reason: str, speaker_user_id: UUID | None, usage: TurnUsage | None = None
    ) -> BotTurnFailed:
        return BotTurnFailed(
            key=f"{BotTurnFailed.type}:{self.id}",
            causation_id=self.id,
            correlation_id=self.chain_id,
            bot_id=self.bot_id,
            origin_event_id=self.origin_event_id,
            origin_plugin=self.origin_plugin,
            conversation_key=self.conversation_key,
            delivery=self.delivery,
            initiator_user_id=speaker_user_id,
            reason=reason,
            usage=usage,
        )


class BotTurnCompleted(BotTurnEvent):
    type: ClassVar[str] = "bot.turn.completed"
    trigger_fields: ClassVar[tuple[str, ...]] = ("origin_plugin", "delivery", "silent")

    text: str
    silent: bool
    usage: TurnUsage | None = None


class BotTurnSkipped(BotTurnEvent):
    type: ClassVar[str] = "bot.turn.skipped"
    trigger_fields: ClassVar[tuple[str, ...]] = ("origin_plugin", "delivery", "reason")

    reason: TurnSkipReason
    subscription_id: UUID | None = None
    answered_by: UUID | None = None
    owner_emails: Annotated[list[str], Field(default_factory=list)]


class BotTurnFailed(BotTurnEvent):
    type: ClassVar[str] = "bot.turn.failed"
    usage: TurnUsage | None = None

    reason: str


class BotReplyFailed(BotTurnEvent):
    type: ClassVar[str] = "bot.reply.failed"
    trigger_fields: ClassVar[tuple[str, ...]] = ("origin_plugin", "uncertain")

    uncertain: bool


class BotToolCalled(BotEvent):
    type: ClassVar[str] = "bot.tool.called"
    starts_workflows: ClassVar[bool] = False

    plugin: str | None
    tool: str
    external_write: bool
    outcome: ToolOutcome
    operation_id: UUID | None = None


class BotTurnResumed(BotEvent):
    type: ClassVar[str] = "bot.turn.resumed"
    starts_workflows: ClassVar[bool] = False


class BotReplyPosted(BotEvent):
    type: ClassVar[str] = "bot.reply.posted"
    starts_workflows: ClassVar[bool] = False

    plugin: str


class BotNoticeRequested(BotEvent):
    type: ClassVar[str] = "bot.notice.requested"
    starts_workflows: ClassVar[bool] = False

    conversation: Conversation
    text: str
    repeats: int = 0


class BotNoticePosted(BotEvent):
    type: ClassVar[str] = "bot.notice.posted"
    starts_workflows: ClassVar[bool] = False

    plugin: str


class BotNoticeFailed(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.notice.failed"

    text: str


type TurnOutcome = BotTurnCompleted | BotTurnSkipped | BotTurnFailed
TURN_OUTCOME_TYPES = (BotTurnCompleted, BotTurnSkipped, BotTurnFailed)
TURN_OUTCOMES = tuple(event.type for event in TURN_OUTCOME_TYPES)
