from enum import StrEnum
from typing import Annotated, ClassVar
from uuid import UUID

from pydantic import Field

from tanuki.schema.access import BotAccessLevel
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.events.base import Event
from tanuki.schema.turn import TurnUsage


class TurnDelivery(StrEnum):
    ORIGIN = "origin"
    NONE = "none"


class TurnSkipReason(StrEnum):
    HOP_LIMIT = "hop_limit"
    BOT_MISSING = "bot_missing"
    ACCESS_DENIED = "access_denied"
    ANSWERED = "answered"


class BotCreated(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("name",)

    bot_id: UUID
    name: str


class BotUpdated(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.updated"
    trigger_fields: ClassVar[tuple[str, ...]] = ("name",)

    bot_id: UUID
    name: str


class BotAvatarChanged(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.avatar.changed"
    trigger_fields: ClassVar[tuple[str, ...]] = ("name",)

    bot_id: UUID
    name: str
    avatar: BotAvatar


class BotDeleted(Event):
    type: ClassVar[str] = "bot.deleted"
    trigger_fields: ClassVar[tuple[str, ...]] = ("name",)

    bot_id: UUID
    name: str


class BotAccessGranted(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.access.granted"
    trigger_fields: ClassVar[tuple[str, ...]] = ("level", "previous_level")

    bot_id: UUID
    user_id: UUID
    email: str
    level: BotAccessLevel
    previous_level: BotAccessLevel | None
    granted_by: UUID | None


class BotAccessRevoked(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.access.revoked"
    trigger_fields: ClassVar[tuple[str, ...]] = ("level",)

    bot_id: UUID
    user_id: UUID
    email: str
    level: BotAccessLevel
    revoked_by: UUID | None


class BotSubscriptionCreated(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.subscription.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("event_type",)

    bot_id: UUID
    subscription_id: UUID
    event_type: str
    created_by: str
    created_by_user_id: UUID | None


class BotSubscriptionDeleted(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.subscription.deleted"
    trigger_fields: ClassVar[tuple[str, ...]] = ("event_type",)

    bot_id: UUID
    subscription_id: UUID
    event_type: str
    deleted_by: str
    deleted_by_user_id: UUID | None


class BotConnectionAssigned(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.connection.assigned"
    trigger_fields: ClassVar[tuple[str, ...]] = ("plugin",)

    bot_id: UUID
    plugin: str
    connection_id: UUID
    connection_name: str
    previous_connection_id: UUID | None
    assigned_by: UUID | None


class BotConnectionUnassigned(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.connection.unassigned"
    trigger_fields: ClassVar[tuple[str, ...]] = ("plugin",)

    bot_id: UUID
    plugin: str
    connection_id: UUID
    connection_name: str
    unassigned_by: UUID | None


class BotSkillUpdated(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.skill.updated"
    trigger_fields: ClassVar[tuple[str, ...]] = ("skill", "replaced")

    bot_id: UUID
    skill: str
    paths: list[str]
    replaced: bool
    updated_by: UUID | None


class BotSkillDeleted(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "bot.skill.deleted"
    trigger_fields: ClassVar[tuple[str, ...]] = ("skill",)

    bot_id: UUID
    skill: str
    deleted_by: UUID | None


class BotTurnEvent(Event):
    activity: ClassVar[bool] = True
    trigger_fields: ClassVar[tuple[str, ...]] = ("origin_plugin", "delivery")
    bot_id: UUID
    origin_event_id: UUID
    origin_plugin: str | None
    conversation_key: str
    delivery: TurnDelivery
    initiator_user_id: UUID | None = None


class BotTurnRequested(BotTurnEvent):
    type: ClassVar[str] = "bot.turn.requested"
    background: bool = False
    isolated: bool = False

    subscription_id: UUID | None
    actor_id: str
    memory_actor_id: str
    instruction: str | None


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
    answered_by: UUID | None = None
    owner_emails: Annotated[list[str], Field(default_factory=list)]


class BotTurnFailed(BotTurnEvent):
    type: ClassVar[str] = "bot.turn.failed"
    usage: TurnUsage | None = None

    reason: str


type TurnOutcome = BotTurnCompleted | BotTurnSkipped | BotTurnFailed
TURN_OUTCOME_TYPES = (BotTurnCompleted, BotTurnSkipped, BotTurnFailed)
TURN_OUTCOMES = tuple(event.type for event in TURN_OUTCOME_TYPES)
