from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


class ConnectionCreated(Event):
    type: ClassVar[str] = "connection.created"

    connection_id: UUID
    plugin: str
    name: str
    created_by: UUID | None


class ConnectionUpdated(Event):
    type: ClassVar[str] = "connection.updated"

    connection_id: UUID
    plugin: str
    name: str
    credential_changed: bool
    updated_by: UUID | None


class ConnectionDeleted(Event):
    type: ClassVar[str] = "connection.deleted"

    connection_id: UUID
    plugin: str
    name: str
    deleted_by: UUID | None
