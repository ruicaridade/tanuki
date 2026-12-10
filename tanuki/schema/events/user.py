from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


class UserCreated(Event):
    type: ClassVar[str] = "user.created"

    user_id: UUID
    email: str


class UserIdentityLinked(Event):
    type: ClassVar[str] = "user.identity.linked"

    user_id: UUID
    plugin: str
    external_id: str
    email: str
