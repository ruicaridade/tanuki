import re
from dataclasses import dataclass
from typing import TYPE_CHECKING
from uuid import UUID

from botocore.exceptions import BotoCoreError, ClientError

from tanuki.models.bot import Bot
from tanuki.plugins.integrations.aws.errors import RoleAssumptionError

if TYPE_CHECKING:
    from types_aiobotocore_sts import STSClient
    from types_aiobotocore_sts.type_defs import TagTypeDef

MAXIMUM_SESSION_NAME = 64
MAXIMUM_BOT_NAME = 32
MAXIMUM_TAG_VALUE = 256
UNSAFE_NAME = re.compile(r"[^\w+=,.@-]")
UNSAFE_TAG = re.compile(r"[^\w.:/=+@-]")
BOT_TAG = "tanuki:bot"
BOT_ID_TAG = "tanuki:bot_id"
SESSION_TAG = "tanuki:session"
INITIATOR_TAG = "tanuki:initiator"


@dataclass(frozen=True)
class AssumedRole:
    secrets: dict[str, str]
    environment: dict[str, str]


class SecurityTokens:
    def __init__(self, client: STSClient, region: str, duration: int) -> None:
        self.client = client
        self.region = region
        self.duration = duration

    async def assume(
        self, bot: Bot, role_arn: str, session_id: str, initiator_user_id: UUID | None
    ) -> AssumedRole:
        try:
            response = await self.client.assume_role(
                RoleArn=role_arn,
                RoleSessionName=session_name(bot=bot.name, session_id=session_id),
                SourceIdentity=str(bot.id),
                Tags=_tags(bot=bot, session_id=session_id, initiator_user_id=initiator_user_id),
                DurationSeconds=self.duration,
            )
        except (BotoCoreError, ClientError) as error:
            raise RoleAssumptionError(bot=bot.name, role_arn=role_arn, reason=str(error)) from error

        credentials = response["Credentials"]

        return AssumedRole(
            secrets={
                "AWS_ACCESS_KEY_ID": credentials["AccessKeyId"],
                "AWS_SECRET_ACCESS_KEY": credentials["SecretAccessKey"],
                "AWS_SESSION_TOKEN": credentials["SessionToken"],
            },
            environment={
                "AWS_REGION": self.region,
                "AWS_DEFAULT_REGION": self.region,
                "AWS_EC2_METADATA_DISABLED": "true",
            },
        )


def session_name(bot: str, session_id: str) -> str:
    prefix = UNSAFE_NAME.sub("-", bot)[:MAXIMUM_BOT_NAME]
    room = MAXIMUM_SESSION_NAME - len(prefix) - 1
    return f"{prefix}-{UNSAFE_NAME.sub('-', session_id)[-room:]}"


def _tags(bot: Bot, session_id: str, initiator_user_id: UUID | None) -> list[TagTypeDef]:
    tags: list[TagTypeDef] = [
        {"Key": BOT_TAG, "Value": _tag_value(value=bot.name)},
        {"Key": BOT_ID_TAG, "Value": str(bot.id)},
        {"Key": SESSION_TAG, "Value": _tag_value(value=session_id)},
    ]

    if initiator_user_id is not None:
        tags.append({"Key": INITIATOR_TAG, "Value": str(initiator_user_id)})

    return tags


def _tag_value(value: str) -> str:
    return UNSAFE_TAG.sub("-", value)[:MAXIMUM_TAG_VALUE]
