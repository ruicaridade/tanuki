from enum import StrEnum
from typing import ClassVar
from uuid import UUID

from tanuki.schema.avatar import BotAvatar
from tanuki.schema.events.base import Event


class TurnDelivery(StrEnum):
    ORIGIN = "origin"
    NONE = "none"


class TurnSkipReason(StrEnum):
    HOP_LIMIT = "hop_limit"
    BOT_MISSING = "bot_missing"


class BotCreated(Event):
    type: ClassVar[str] = "bot.created"

    bot_id: UUID
    name: str


class BotUpdated(Event):
    type: ClassVar[str] = "bot.updated"

    bot_id: UUID
    name: str
    harness_changed: bool


class BotHarnessRequested(Event):
    type: ClassVar[str] = "bot.harness.requested"

    bot_id: UUID
    name: str


class BotAvatarChanged(Event):
    type: ClassVar[str] = "bot.avatar.changed"

    bot_id: UUID
    name: str
    avatar: BotAvatar


class BotMemoryRequested(Event):
    type: ClassVar[str] = "bot.memory.requested"

    bot_id: UUID
    name: str


class BotDeleted(Event):
    type: ClassVar[str] = "bot.deleted"

    bot_id: UUID
    name: str
    harness_id: str | None
    memory_id: str | None = None


class BotTurnEvent(Event):
    bot_id: UUID
    origin_event_id: UUID
    origin_plugin: str
    conversation_key: str
    delivery: TurnDelivery


class BotTurnRequested(BotTurnEvent):
    type: ClassVar[str] = "bot.turn.requested"

    subscription_id: UUID
    actor_id: str
    memory_actor_id: str
    instruction: str | None
    max_concurrency: int


class BotTurnCompleted(BotTurnEvent):
    type: ClassVar[str] = "bot.turn.completed"

    text: str
    silent: bool


class BotTurnSkipped(BotTurnEvent):
    type: ClassVar[str] = "bot.turn.skipped"

    reason: TurnSkipReason


class BotTurnFailed(BotTurnEvent):
    type: ClassVar[str] = "bot.turn.failed"

    reason: str
