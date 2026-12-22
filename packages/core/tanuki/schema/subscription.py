from datetime import datetime
from enum import StrEnum
from typing import Annotated
from uuid import UUID

from pydantic import ConfigDict, Field, StringConstraints

from tanuki.schema.base import Schema
from tanuki.schema.events.bot import TurnDelivery

SubscriptionField = Annotated[str, StringConstraints(pattern=r"^[a-z][a-z0-9_]{0,63}$")]
SubscriptionInstruction = Annotated[
    str, StringConstraints(strip_whitespace=True, min_length=1, max_length=4000)
]


def match_partition(bot_id: UUID, conversation_key: str) -> str:
    return f"subscription:{bot_id}:{conversation_key}"


class SubscriptionOrigin(StrEnum):
    USER = "user"
    BOT = "bot"
    SYSTEM = "system"


class SubscriptionOperator(StrEnum):
    EQUALS = "equals"
    NOT_EQUALS = "not_equals"
    CONTAINS = "contains"


class SubscriptionCondition(Schema):
    field: SubscriptionField
    operator: SubscriptionOperator
    value: str | bool | None


class SubscriptionFilter(Schema):
    conditions: Annotated[list[SubscriptionCondition], Field(default_factory=list)]
    in_conversation: bool = False


class SubscriptionCreate(Schema):
    event_type: Annotated[str, StringConstraints(max_length=100)]
    filter: SubscriptionFilter
    instruction: SubscriptionInstruction | None = None
    delivery: TurnDelivery = TurnDelivery.ORIGIN
    expires_at: datetime | None = None


class SubscriptionDelete(Schema):
    subscription_id: UUID


class SubscriptionDetail(Schema):
    model_config = ConfigDict(from_attributes=True)

    id: UUID
    event_type: str
    filter: SubscriptionFilter
    instruction: str | None
    delivery: TurnDelivery
    origin: SubscriptionOrigin = SubscriptionOrigin.USER
    created_by: str
    expires_at: datetime | None
    created_at: datetime


class SubscriptionTypeListItem(Schema):
    event_type: str
    plugin: str
    fields: list[str]
