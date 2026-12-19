from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import PersonalEvent


class ApiMessageReceived(PersonalEvent):
    type: ClassVar[str] = "api.message.received"

    bot_id: UUID
    session_id: str
    text: str

    @property
    def conversation_key(self) -> str:
        return f"api:{self.user_id.hex}:{self.session_id}"


class McpCallReceived(PersonalEvent):
    type: ClassVar[str] = "mcp.call.received"
    bot_id: UUID
    tool: str


class McpCallCompleted(PersonalEvent):
    type: ClassVar[str] = "mcp.call.completed"
    bot_id: UUID
    request_id: UUID
    failed: bool
