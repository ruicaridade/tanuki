from datetime import datetime
from typing import Annotated
from uuid import UUID

from pydantic import Field, StringConstraints

from tanuki.schema.base import Schema

PLUGIN_NAME = "aws"

RoleArn = Annotated[
    str,
    StringConstraints(
        strip_whitespace=True,
        min_length=1,
        max_length=2048,
        pattern=r"^arn:aws(-[a-z]+)?:iam::\d{12}:role/[\w+=,.@/-]+$",
    ),
    Field(description="ARN of the IAM role the bot acts as, as arn:aws:iam::123456789012:role/tanuki-bot/x"),
]


class BotRoleUpdate(Schema):
    role_arn: RoleArn


class BotRoleDetail(Schema):
    bot: str
    role_arn: str
    assigned_by: UUID | None
    updated_at: datetime
