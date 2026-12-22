from typing import Literal
from uuid import UUID

from mcp.types import ContentBlock
from pydantic import AnyHttpUrl, BaseModel, Field, JsonValue, SecretStr, model_validator

from tanuki.schema.access import BotAccessLevel
from tanuki.schema.base import Schema
from tanuki.schema.connection import PluginName
from tanuki.schema.permission import ArgumentRule, Decision, ToolName
from tanuki_protocol.runtime import CALL_ID_META


class McpGrant(Schema):
    token: SecretStr = Field(min_length=32)
    user_id: UUID
    bot: str
    tools: frozenset[str]


class McpRequest(BaseModel):
    jsonrpc: Literal["2.0"]
    method: str
    id: str | int | None = None
    params: dict[str, JsonValue] = Field(default_factory=dict)


class McpCallMeta(BaseModel):
    call_id: str | None = Field(default=None, alias=CALL_ID_META, min_length=1)


class McpCall(BaseModel):
    name: str
    arguments: dict[str, JsonValue] = Field(default_factory=dict)
    meta: McpCallMeta | None = Field(default=None, alias="_meta")


class McpDefinition(Schema):
    name: str
    description: str
    input_schema: dict[str, JsonValue] = Field(serialization_alias="inputSchema")


class McpResult(Schema):
    content: list[ContentBlock]
    structured_content: JsonValue = Field(default=None, serialization_alias="structuredContent")
    is_error: bool = Field(default=False, serialization_alias="isError")


class McpError(Schema):
    code: int
    message: str


class McpResponse(Schema):
    jsonrpc: Literal["2.0"] = "2.0"
    id: str | int | None
    result: JsonValue | McpResult | None = None
    error: McpError | None = None


class McpToolDeclaration(Schema):
    name: ToolName
    description: str = Field(min_length=1)
    level: BotAccessLevel = BotAccessLevel.USE
    default: Decision = Decision.DENY
    constraints: tuple[ArgumentRule, ...] = ()
    enforced: dict[str, str | bool] = Field(default_factory=dict)
    arguments: frozenset[str] | None = None


class McpDeployment(Schema):
    name: PluginName
    url: AnyHttpUrl
    tools: tuple[McpToolDeclaration, ...] = Field(min_length=1)

    @model_validator(mode="after")
    def validate_endpoint(self) -> McpDeployment:
        if self.url.scheme != "https" or any(
            part is not None
            for part in (self.url.username, self.url.password, self.url.fragment, self.url.query)
        ):
            raise ValueError("MCP endpoints must be HTTPS URLs without credentials, query or fragment")
        return self


class McpCredential(Schema):
    token: SecretStr = Field(min_length=1)
    audience: AnyHttpUrl
