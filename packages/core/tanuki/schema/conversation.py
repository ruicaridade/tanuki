from uuid import UUID

from pydantic import JsonValue

from tanuki.schema.base import Schema


class Conversation(Schema):
    bot_id: UUID
    plugin: str
    event_type: str
    payload: dict[str, JsonValue]
