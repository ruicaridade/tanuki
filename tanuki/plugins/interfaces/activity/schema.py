from datetime import datetime
from decimal import Decimal
from typing import Annotated
from uuid import UUID

from pydantic import Field

from tanuki.schema.base import Schema
from tanuki.schema.turn import TurnUsage


class EventListItem(Schema):
    id: UUID
    bot_id: UUID
    type: str
    occurred_at: datetime
    correlation_id: UUID


UsageDays = Annotated[int, Field(ge=1, le=30)]


class TurnScope(Schema):
    automation_sources: list[str]
    bot_ids: list[str]
    editable: list[str]
    since: datetime | None


class UsageListItem(Schema):
    bot_id: UUID | None
    turns: int
    metered: int
    priced: int
    input_tokens: int
    output_tokens: int
    cost_usd: Decimal | None


class UsageDetail(Schema):
    total: UsageListItem
    bots: list[UsageListItem]


class TurnListItem(Schema):
    id: UUID
    bot_id: UUID
    source: str
    occurred_at: datetime
    completed_at: datetime | None
    outcome: str | None
    prompt: str | None
    trigger: str
    private: bool
    usage: TurnUsage | None
    correlation_id: UUID
    origin_id: UUID
    subscription_id: UUID | None
