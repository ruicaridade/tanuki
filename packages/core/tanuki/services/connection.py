import asyncio
from collections.abc import Mapping
from typing import override
from uuid import UUID

from pydantic import BaseModel, JsonValue, TypeAdapter, ValidationError
from sqlalchemy.exc import IntegrityError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.base import TanukiError
from tanuki.errors.connection import (
    BotConnectionExistsError,
    BotConnectionNotFoundError,
    ConnectionChangedError,
    ConnectionCheckError,
    ConnectionExistsError,
    ConnectionInUseError,
    ConnectionInvalidError,
    ConnectionNotFoundError,
    IntegrationNotFoundError,
)
from tanuki.errors.identity import AdminRequiredError
from tanuki.lib.engine.events import EventSink
from tanuki.lib.secrets import SecretSeal
from tanuki.models.bot import Bot
from tanuki.models.connection import BotConnection, Connection
from tanuki.plugin.integration import AnyIntegration
from tanuki.proto import ConnectionProtocol, IdentityProtocol
from tanuki.queries import connection as connections
from tanuki.queries import user as users
from tanuki.schema.connection import (
    BotConnectionDetail,
    BotConnectionUpdate,
    BotConnectionVersion,
    ConnectionCreate,
    ConnectionDetail,
    ConnectionListItem,
    ConnectionPatch,
    ConnectionTypeListItem,
    JsonObject,
    UnsealedConnection,
)
from tanuki.schema.events.bot import BotConnectionAssigned, BotConnectionUnassigned
from tanuki.schema.events.connection import ConnectionCreated, ConnectionDeleted, ConnectionUpdated

JSON_OBJECT = TypeAdapter(dict[str, JsonValue])


class ConnectionService(ConnectionProtocol):
    def __init__(
        self,
        db: AsyncSession,
        events: EventSink,
        secrets: SecretSeal,
        integrations: Mapping[str, AnyIntegration],
        identities: IdentityProtocol,
    ) -> None:
        self.db = db
        self.events = events
        self.secrets = secrets
        self.integrations = integrations
        self.identities = identities

    @override
    async def is_admin(self, user_id: UUID | None) -> bool:
        person = None if user_id is None else await users.find_user(db=self.db, user_id=user_id)
        return person is not None and self.identities.is_admin(user=person)

    @override
    async def require_admin(self, user_id: UUID | None) -> None:
        if not await self.is_admin(user_id=user_id):
            raise AdminRequiredError

    @override
    def list_types(self) -> list[ConnectionTypeListItem]:
        return [integration.describe() for integration in self.integrations.values()]

    @override
    async def list_connections(self) -> list[ConnectionListItem]:
        assignments: dict[tuple[str, str], list[str]] = {}
        for plugin, name, bot in await connections.list_connections(db=self.db):
            bots = assignments.setdefault((plugin, name), [])
            if bot is not None:
                bots.append(bot)

        return [
            ConnectionListItem(plugin=plugin, name=name, bots=bots)
            for (plugin, name), bots in assignments.items()
        ]

    @override
    async def check_connection(self, plugin: str, name: str) -> None:
        integration = self._integration(plugin=plugin)
        connection = await self._find(plugin=plugin, name=name)

        try:
            async with asyncio.timeout(15):
                await integration.check_connection(
                    credential=integration.credential_model.model_validate_json(
                        self.secrets.open(sealed=connection.credential)
                    ),
                    settings=integration.settings_model.model_validate(connection.settings),
                )
        except (TanukiError, TimeoutError, ValidationError) as error:
            raise ConnectionCheckError() from error

    @override
    async def read_connection(self, plugin: str, name: str) -> ConnectionDetail:
        connection = await self._find(plugin=plugin, name=name)
        return await self._detail(connection=connection)

    @override
    async def create_connection(self, draft: ConnectionCreate, created_by: UUID | None) -> ConnectionDetail:
        integration = self._integration(plugin=draft.plugin)

        if await connections.exists_connection(db=self.db, plugin=draft.plugin, name=draft.name):
            raise ConnectionExistsError(plugin=draft.plugin, name=draft.name)

        credential = self._seal(integration=integration, credential=draft.credential)
        settings = _settings(
            plugin=draft.plugin, field="settings", model=integration.settings_model, value=draft.settings
        )
        try:
            async with self.db.begin_nested():
                connection = await connections.create_connection(
                    db=self.db,
                    plugin=draft.plugin,
                    name=draft.name,
                    credential=credential,
                    settings=settings,
                    created_by=created_by,
                )
        except IntegrityError as error:
            if not await connections.exists_connection(db=self.db, plugin=draft.plugin, name=draft.name):
                raise

            raise ConnectionExistsError(plugin=draft.plugin, name=draft.name) from error

        await self.events.emit(
            event=ConnectionCreated(
                connection_id=connection.id,
                plugin=connection.plugin,
                name=connection.name,
                created_by=created_by,
            )
        )
        return await self._detail(connection=connection)

    @override
    async def update_connection(
        self, plugin: str, name: str, changes: ConnectionPatch, updated_by: UUID | None
    ) -> ConnectionDetail:
        integration = self._integration(plugin=plugin)
        connection = await self._find(plugin=plugin, name=name)

        credential = (
            connection.credential
            if changes.credential is None
            else self._seal(integration=integration, credential=changes.credential)
        )
        settings = (
            connection.settings
            if changes.settings is None
            else _settings(
                plugin=plugin, field="settings", model=integration.settings_model, value=changes.settings
            )
        )
        if changes.credential is None and any(
            settings.get(field) != connection.settings.get(field)
            for field in integration.credential_bound_fields
        ):
            raise ConnectionInvalidError(
                plugin=plugin,
                field="settings",
                reason="provide new credentials when changing the provider address",
            )

        updated = await connections.update_connection(
            db=self.db, connection=connection, credential=credential, settings=settings
        )

        await self.events.emit(
            event=ConnectionUpdated(
                connection_id=updated.id,
                plugin=updated.plugin,
                name=updated.name,
                credential_changed=changes.credential is not None,
                updated_by=updated_by,
            )
        )
        return await self._detail(connection=updated)

    @override
    async def delete_connection(self, plugin: str, name: str, deleted_by: UUID | None) -> None:
        connection = await self._find(plugin=plugin, name=name)
        bots = list(await connections.list_connected_bot_names(db=self.db, connection_id=connection.id))

        if bots:
            raise ConnectionInUseError(plugin=plugin, name=name, bots=bots)

        connection_id = connection.id
        await connections.delete_connection(db=self.db, connection=connection)
        await self.events.emit(
            event=ConnectionDeleted(
                connection_id=connection_id, plugin=plugin, name=name, deleted_by=deleted_by
            )
        )

    @override
    async def list_bot_connections(self, bot: Bot) -> list[BotConnectionDetail]:
        found = await connections.list_bot_connections(db=self.db, bot_id=bot.id)
        return [_assignment_detail(assignment=assignment) for assignment in found]

    @override
    async def assign(
        self, bot: Bot, plugin: str, request: BotConnectionUpdate, assigned_by: UUID | None
    ) -> BotConnectionDetail:
        integration = self._integration(plugin=plugin)
        connection = await self._find(plugin=plugin, name=request.connection)
        settings = _settings(
            plugin=plugin, field="bot settings", model=integration.bot_settings_model, value=request.settings
        )

        held = await connections.find_bot_connection(db=self.db, bot_id=bot.id, plugin=plugin)

        if held is None:
            created = await connections.create_bot_connection(
                db=self.db, bot_id=bot.id, connection=connection, settings=settings, assigned_by=assigned_by
            )
            await self._assigned(bot=bot, connection=connection, previous=None, assigned_by=assigned_by)
            return _assignment_detail(assignment=created)

        previous = held.connection_id
        unchanged = previous == connection.id and held.settings == settings
        updated = await connections.update_bot_connection(
            db=self.db, assignment=held, connection=connection, settings=settings, assigned_by=assigned_by
        )

        if not unchanged:
            await self._assigned(bot=bot, connection=connection, previous=previous, assigned_by=assigned_by)

        return _assignment_detail(assignment=updated)

    @override
    async def connect(
        self, bot: Bot, plugin: str, request: BotConnectionUpdate, assigned_by: UUID | None
    ) -> BotConnectionDetail:
        integration = self._integration(plugin=plugin)
        connection = await self._find(plugin=plugin, name=request.connection)
        settings = _settings(
            plugin=plugin, field="bot settings", model=integration.bot_settings_model, value=request.settings
        )

        try:
            async with self.db.begin_nested():
                created = await connections.create_bot_connection(
                    db=self.db,
                    bot_id=bot.id,
                    connection=connection,
                    settings=settings,
                    assigned_by=assigned_by,
                )
        except IntegrityError as error:
            if not await connections.exists_bot_connection(db=self.db, bot_id=bot.id, plugin=plugin):
                raise

            raise BotConnectionExistsError(bot=bot.name, plugin=plugin) from error

        await self._assigned(bot=bot, connection=connection, previous=None, assigned_by=assigned_by)
        return _assignment_detail(assignment=created)

    @override
    async def unassign(self, bot: Bot, plugin: str, unassigned_by: UUID | None) -> None:
        held = await connections.find_bot_connection(db=self.db, bot_id=bot.id, plugin=plugin)

        if held is None:
            raise BotConnectionNotFoundError(bot=bot.name, plugin=plugin)

        connection_id = held.connection_id
        connection_name = held.connection.name

        await connections.delete_bot_connection(db=self.db, assignment=held)
        await self.events.emit(
            event=BotConnectionUnassigned(
                bot_id=bot.id,
                plugin=plugin,
                connection_id=connection_id,
                connection_name=connection_name,
                unassigned_by=unassigned_by,
            )
        )

    @override
    async def resolve_assignment(self, plugin: str, binding: BotConnectionVersion) -> UnsealedConnection:
        assignment = await connections.find_bot_connection(db=self.db, bot_id=binding.bot_id, plugin=plugin)
        if not assignment or BotConnectionVersion.model_validate(assignment, from_attributes=True) != binding:
            raise ConnectionChangedError()
        return self._unseal(assignment=assignment)

    @override
    async def unsealed(self, bot: Bot) -> dict[str, UnsealedConnection]:
        found = await connections.list_bot_connections(db=self.db, bot_id=bot.id)
        return {
            assignment.plugin: self._unseal(assignment=assignment)
            for assignment in found
            if assignment.plugin in self.integrations
        }

    def _unseal(self, assignment: BotConnection) -> UnsealedConnection:
        return UnsealedConnection(
            binding=BotConnectionVersion.model_validate(assignment, from_attributes=True),
            id=assignment.connection.id,
            name=assignment.connection.name,
            credential=JSON_OBJECT.validate_json(self.secrets.open(sealed=assignment.connection.credential)),
            settings=assignment.connection.settings,
            bot_settings=assignment.settings,
        )

    async def _assigned(
        self, *, bot: Bot, connection: Connection, previous: UUID | None, assigned_by: UUID | None
    ) -> None:
        await self.events.emit(
            event=BotConnectionAssigned(
                bot_id=bot.id,
                plugin=connection.plugin,
                connection_id=connection.id,
                connection_name=connection.name,
                previous_connection_id=previous,
                assigned_by=assigned_by,
            )
        )

    def _integration(self, plugin: str) -> AnyIntegration:
        if plugin not in self.integrations:
            raise IntegrationNotFoundError(plugin=plugin, known=sorted(self.integrations))

        return self.integrations[plugin]

    def _seal(self, integration: AnyIntegration, credential: JsonObject) -> str:
        _validate(
            plugin=integration.name, field="credential", model=integration.credential_model, value=credential
        )
        return self.secrets.seal(value=JSON_OBJECT.dump_json(credential).decode())

    async def _find(self, plugin: str, name: str) -> Connection:
        connection = await connections.find_connection(db=self.db, plugin=plugin, name=name)

        if connection is None:
            raise ConnectionNotFoundError(plugin=plugin, name=name)

        return connection

    async def _detail(self, connection: Connection) -> ConnectionDetail:
        return ConnectionDetail(
            plugin=connection.plugin,
            name=connection.name,
            settings=connection.settings,
            bots=list(await connections.list_connected_bot_names(db=self.db, connection_id=connection.id)),
            created_at=connection.created_at,
            updated_at=connection.updated_at,
        )


def _validate(plugin: str, field: str, model: type[BaseModel], value: JsonObject) -> BaseModel:
    try:
        return model.model_validate(value)
    except ValidationError as error:
        reason = "; ".join(
            f"{'.'.join(str(part) for part in problem['loc']) or field}: {problem['msg']}"
            for problem in error.errors(include_input=False, include_url=False)
        )
        raise ConnectionInvalidError(plugin=plugin, field=field, reason=reason) from error


def _settings(plugin: str, field: str, model: type[BaseModel], value: JsonObject) -> JsonObject:
    parsed = _validate(plugin=plugin, field=field, model=model, value=value)
    return JSON_OBJECT.validate_python(parsed.model_dump(mode="json"))


def _assignment_detail(assignment: BotConnection) -> BotConnectionDetail:
    return BotConnectionDetail(
        plugin=assignment.plugin, connection=assignment.connection.name, settings=assignment.settings
    )
