from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


class ApiMessageReceived(Event):
    type: ClassVar[str] = "api.message.received"

    bot_id: UUID
    user_id: UUID
    session_id: str
    text: str

    @property
    def conversation_key(self) -> str:
        return f"api:{self.user_id.hex}:{self.session_id}"
