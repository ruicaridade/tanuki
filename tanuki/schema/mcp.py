from typing import Literal
from uuid import UUID

from pydantic import BaseModel, Field, JsonValue, SecretStr

from tanuki.schema.base import Schema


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


class McpCall(BaseModel):
    name: str
    arguments: dict[str, JsonValue] = Field(default_factory=dict)


class McpDefinition(Schema):
    name: str
    description: str
    input_schema: dict[str, JsonValue] = Field(serialization_alias="inputSchema")


class McpContent(Schema):
    type: Literal["text", "image"] = "text"
    text: str | None = None
    data: str | None = None
    mime_type: str | None = Field(default=None, serialization_alias="mimeType")


class McpResult(Schema):
    content: list[McpContent]
    is_error: bool = Field(default=False, serialization_alias="isError")


class McpError(Schema):
    code: int
    message: str


class McpResponse(Schema):
    jsonrpc: Literal["2.0"] = "2.0"
    id: str | int | None
    result: JsonValue | McpResult | None = None
    error: McpError | None = None
