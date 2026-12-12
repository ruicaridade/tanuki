from datetime import datetime
from typing import Annotated
from uuid import UUID

from pydantic import Field, StringConstraints

from tanuki.schema.access import BotAccessLevel
from tanuki.schema.base import Schema
from tanuki.schema.bot import BotListItem
from tanuki.schema.identity import UserDetail
from tanuki.schema.subscription import SubscriptionCreate, SubscriptionDetail, SubscriptionTypeListItem
from tanuki.schema.turn import TurnUsage


class DashboardBot(BotListItem):
    id: UUID
    level: BotAccessLevel
    builtin: bool
    portrait: str
    connections: list[str]


class ModelOption(Schema):
    id: str
    name: str


class TriggerOption(SubscriptionTypeListItem):
    reply: bool
    requires_connection: bool


class SignInDetail(Schema):
    oidc: bool


class WorkspaceDetail(Schema):
    user: UserDetail
    bots: list[DashboardBot]
    models: list[ModelOption]
    default_model: str
    tools: list[str]
    plugins: list[str]
    triggers: list[TriggerOption]


class NotificationListItem(Schema):
    id: UUID
    bot_id: UUID
    occurred_at: datetime
    title: str
    text: str


class EventListItem(Schema):
    id: UUID
    bot_id: UUID
    type: str
    occurred_at: datetime
    correlation_id: UUID


class TurnListItem(Schema):
    id: UUID
    bot_id: UUID
    conversation: str
    source: str
    occurred_at: datetime
    completed_at: datetime | None
    outcome: str | None
    prompt: str
    reply: str | None
    usage: TurnUsage | None
    correlation_id: UUID
    origin_id: UUID
    subscription_id: UUID | None


class WorkflowMetadata(Schema):
    title: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=90)]
    positions: Annotated[list[Annotated[int, Field(ge=-10000, le=10000)]], Field(min_length=6, max_length=6)]
    destination: (
        Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=300)] | None
    ) = None


class WorkflowCreate(WorkflowMetadata):
    subscription: SubscriptionCreate
    replaces: UUID | None = None


class WorkflowDetail(Schema):
    bot_id: UUID
    subscription: SubscriptionDetail
    layout: WorkflowMetadata | None
