from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


class AwsRoleAssigned(Event):
    type: ClassVar[str] = "aws.role.assigned"

    bot_id: UUID
    role_arn: str
    assigned_by: UUID


class AwsRoleRemoved(Event):
    type: ClassVar[str] = "aws.role.removed"

    bot_id: UUID
    role_arn: str
    removed_by: UUID
