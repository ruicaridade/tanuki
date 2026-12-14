from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


class ConnectionCreated(Event):
    type: ClassVar[str] = "connection.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("plugin",)

    connection_id: UUID
    plugin: str
    name: str
    created_by: UUID | None


class ConnectionUpdated(Event):
    type: ClassVar[str] = "connection.updated"
    trigger_fields: ClassVar[tuple[str, ...]] = ("plugin", "credential_changed")

    connection_id: UUID
    plugin: str
    name: str
    credential_changed: bool
    updated_by: UUID | None


class ConnectionDeleted(Event):
    type: ClassVar[str] = "connection.deleted"
    trigger_fields: ClassVar[tuple[str, ...]] = ("plugin",)

    connection_id: UUID
    plugin: str
    name: str
    deleted_by: UUID | None
