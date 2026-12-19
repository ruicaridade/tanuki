from datetime import datetime
from decimal import Decimal
from typing import Annotated
from uuid import UUID

from pydantic import Field, PositiveInt, model_validator

from tanuki.schema.base import Schema
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.permission import Decision, PluginGrant, ToolName

Limit = Annotated[Decimal, Field(gt=0, max_digits=16, decimal_places=8)]


class ControlUpdate(Schema):
    paused: bool = False
    hourly_usd: Limit | None = None
    daily_usd: Limit | None = None
    hourly_requests: PositiveInt | None = None
    daily_requests: PositiveInt | None = None
    tool_grants: list[PluginGrant] = Field(default_factory=list, max_length=500)
    denied_tools: list[ToolName] = Field(default_factory=list, max_length=500)
    approval_tools: list[ToolName] = Field(default_factory=list, max_length=100)

    @model_validator(mode="after")
    def unique_grants(self) -> ControlUpdate:
        if len({(grant.plugin, grant.tool) for grant in self.tool_grants}) != len(self.tool_grants):
            raise ValueError("Duplicate plugin tool grant")
        return self

    def grant(self, plugin: str, tool: str) -> PluginGrant | None:
        return next((item for item in self.tool_grants if item.plugin == plugin and item.tool == tool), None)

    def decision(self, plugin: str | None, tool: str, binding: BotConnectionVersion | None) -> Decision:
        if tool in self.denied_tools:
            return Decision.DENY
        if plugin is not None:
            grant = self.grant(plugin=plugin, tool=tool)
            if grant is None or grant.binding != binding or grant.decision == Decision.DENY:
                return Decision.DENY
            if grant.decision == Decision.APPROVAL:
                return Decision.APPROVAL
        return Decision.APPROVAL if tool in self.approval_tools else Decision.ALLOW


class ApprovalDetail(Schema):
    id: UUID
    request_id: UUID
    tool: str
    arguments: str
    expires_at: datetime
    approved: bool | None


class ApprovalUpdate(Schema):
    approved: bool
