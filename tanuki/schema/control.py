from datetime import datetime
from decimal import Decimal
from typing import Annotated
from uuid import UUID

from pydantic import Field, PositiveInt, StringConstraints

from tanuki.schema.base import Schema

Limit = Annotated[Decimal, Field(gt=0, max_digits=16, decimal_places=8)]
ToolName = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=200)]


class ControlUpdate(Schema):
    paused: bool = False
    hourly_usd: Limit | None = None
    daily_usd: Limit | None = None
    hourly_requests: PositiveInt | None = None
    daily_requests: PositiveInt | None = None
    approval_tools: list[ToolName] = Field(default_factory=list, max_length=100)


class ApprovalDetail(Schema):
    id: UUID
    request_id: UUID
    tool: str
    arguments: str
    expires_at: datetime
    approved: bool | None


class ApprovalUpdate(Schema):
    approved: bool
