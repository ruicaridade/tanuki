from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import BotEvent, PersonalEvent


class ApiMessageReceived(PersonalEvent, BotEvent):
    type: ClassVar[str] = "api.message.received"

    session_id: str
    text: str

    @property
    def conversation_key(self) -> str:
        return f"api:{self.user_id.hex}:{self.session_id}"


class McpCallReceived(PersonalEvent, BotEvent):
    type: ClassVar[str] = "mcp.call.received"
    tool: str


class McpCallCompleted(PersonalEvent, BotEvent):
    type: ClassVar[str] = "mcp.call.completed"
    request_id: UUID
    failed: bool
