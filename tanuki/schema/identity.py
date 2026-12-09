from typing import Annotated
from uuid import UUID

from pydantic import StringConstraints

from tanuki.schema.base import Schema

IdentityPlugin = Annotated[str, StringConstraints(min_length=1, max_length=50)]
IdentitySubject = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=200)]
UserEmail = Annotated[
    str, StringConstraints(strip_whitespace=True, to_lower=True, min_length=3, max_length=320)
]


class VerifiedIdentity(Schema):
    plugin: IdentityPlugin
    external_id: IdentitySubject
    email: UserEmail


class UserDetail(Schema):
    id: UUID
    email: str
    admin: bool
