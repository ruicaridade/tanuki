from datetime import datetime
from typing import Annotated
from uuid import UUID

from pydantic import AliasChoices, AliasPath, Field, JsonValue, StringConstraints

from tanuki.schema.base import Schema
from tanuki.schema.bot import BotName

ConnectionHandle = Annotated[str, StringConstraints(pattern=r"^[a-z][a-z0-9-]{0,49}$")]
PluginHandle = Annotated[str, StringConstraints(pattern=r"^[a-z][a-z0-9_]{0,49}$")]
ConnectionName = Annotated[
    ConnectionHandle, Field(description="Short handle for the connection, such as 'readonly' or 'admin'")
]
PluginName = Annotated[
    PluginHandle, Field(description="The integration's plugin name, as list_connection_types names it")
]
JsonObject = dict[str, JsonValue]


class ConnectionCreate(Schema):
    plugin: PluginName
    name: ConnectionName
    credential: JsonObject
    settings: Annotated[JsonObject, Field(default_factory=dict)]


class ConnectionPatch(Schema):
    credential: JsonObject | None = None
    settings: JsonObject | None = None


class ConnectionDetail(Schema):
    plugin: str
    name: str
    settings: JsonObject
    bots: list[str]
    created_at: datetime
    updated_at: datetime


class ConnectionListItem(Schema):
    plugin: str
    name: str
    bots: list[str]


class ConnectionTypeListItem(Schema):
    checkable: bool = False
    plugin: str
    description: str
    credential_schema: JsonObject
    settings_schema: JsonObject
    bot_settings_schema: JsonObject


class BotConnectionUpdate(Schema):
    connection: ConnectionHandle
    settings: Annotated[JsonObject, Field(default_factory=dict)]


class BotConnectionDetail(Schema):
    plugin: str
    connection: str
    settings: JsonObject


class BotConnectionVersion(Schema):
    bot_id: UUID
    connection_id: UUID
    id: UUID
    updated_at: datetime
    connection_updated_at: Annotated[
        datetime,
        Field(validation_alias=AliasChoices("connection_updated_at", AliasPath("connection", "updated_at"))),
    ]


class UnsealedConnection(Schema):
    binding: BotConnectionVersion
    id: UUID
    name: str
    credential: JsonObject
    settings: JsonObject
    bot_settings: JsonObject


class ConnectionBuilderBot(Schema):
    bot: Annotated[BotName, Field(description="Handle of the bot")]


class ConnectionBuilderAssign(Schema):
    bot: Annotated[BotName, Field(description="Handle of the bot to connect")]
    plugin: PluginName
    connection: Annotated[ConnectionName, Field(description="Name of the connection, from list_connections")]
    settings: Annotated[
        JsonObject,
        Field(
            default_factory=dict,
            description="Settings for this bot, matching the plugin's bot_settings_schema; omit for defaults",
        ),
    ]


class ConnectionBuilderUnassign(Schema):
    bot: Annotated[BotName, Field(description="Handle of the bot to disconnect")]
    plugin: PluginName
