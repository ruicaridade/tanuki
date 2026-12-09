from datetime import datetime
from enum import StrEnum
from typing import Annotated
from uuid import UUID

from pydantic import Field

from tanuki.schema.base import Schema, describe_choices
from tanuki.schema.bot import BotName
from tanuki.schema.identity import UserEmail, VerifiedIdentity


class BotAccessLevel(StrEnum):
    USE = "use"
    EDIT = "edit"
    OWNER = "owner"

    @property
    def rank(self) -> int:
        return ACCESS_RANKS[self]


ACCESS_RANKS = {BotAccessLevel.USE: 1, BotAccessLevel.EDIT: 2, BotAccessLevel.OWNER: 3}
ACCESS_LEVELS = {
    BotAccessLevel.USE: "talk to the bot and start its turns",
    BotAccessLevel.EDIT: "also change the bot, its profile and its subscriptions",
    BotAccessLevel.OWNER: "also give and take away access, and delete the bot",
}

AccessLevel = Annotated[BotAccessLevel, Field(description=describe_choices(ACCESS_LEVELS))]


class TurnInitiator(Schema):
    user_id: UUID | None = None
    identity: VerifiedIdentity | None = None


class BotGrantCreate(Schema):
    email: UserEmail
    level: AccessLevel


class BotGrantListItem(Schema):
    email: str
    level: BotAccessLevel
    granted_by: str | None
    created_at: datetime


class BotBuilderGrant(Schema):
    bot: Annotated[BotName, Field(description="Handle of the bot to share")]
    email: Annotated[UserEmail, Field(description="Work email of the person to give access to")]
    level: AccessLevel


class BotBuilderRevoke(Schema):
    bot: Annotated[BotName, Field(description="Handle of the bot to take access to away")]
    email: Annotated[UserEmail, Field(description="Work email of the person losing access")]


class BotBuilderAccess(Schema):
    bot: Annotated[BotName, Field(description="Handle of the bot whose access to list")]
