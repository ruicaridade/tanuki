from typing import Annotated

from fastapi import APIRouter, Depends, Query

from tanuki.errors.base import TanukiError
from tanuki.errors.connection import BotConnectionNotFoundError, ConnectionCheckError
from tanuki.lib.dependencies import Database, EditableBot, get_admin_user
from tanuki.lib.secrets import SecretSeal
from tanuki.lib.state import CurrentRuntime
from tanuki.plugins.google_drive.plugin import GoogleDrivePlugin
from tanuki.plugins.google_drive.proto import GoogleDriveReadProtocol
from tanuki.plugins.google_drive.schema import (
    PLUGIN_NAME,
    GoogleDriveBotSettings,
    GoogleDriveCredential,
    GoogleDriveFileKind,
    GoogleDriveSearch,
    GoogleDriveSearchDetail,
    GoogleDriveSettings,
)
from tanuki.plugins.google_drive.service import GoogleDriveService
from tanuki.queries.connection import find_bot_connection

router = APIRouter(prefix="/google_drive", dependencies=[Depends(get_admin_user)])


async def get_reader(db: Database, runtime: CurrentRuntime, bot: EditableBot) -> GoogleDriveReadProtocol:
    assignment = await find_bot_connection(db=db, bot_id=bot.id, plugin=PLUGIN_NAME)
    if assignment is None:
        raise BotConnectionNotFoundError(bot=bot.name, plugin=PLUGIN_NAME)

    plugin = runtime.plugin_registry.plugin(kind=GoogleDrivePlugin)
    connection = assignment.connection
    settings = GoogleDriveBotSettings.model_validate(assignment.settings)
    seal = SecretSeal(key=runtime.settings.secret_key)
    client = plugin.client(
        identifier=connection.id,
        credential=GoogleDriveCredential.model_validate_json(seal.open(sealed=connection.credential)),
        settings=GoogleDriveSettings.model_validate(connection.settings),
    )
    return GoogleDriveService(client=client, drives=settings.drives, all_drives=settings.all_drives)


ReaderDep = Annotated[GoogleDriveReadProtocol, Depends(get_reader)]


@router.get("/bots/{name}/folders")
async def folders(
    reader: ReaderDep, search: Annotated[str, Query(max_length=200)] = ""
) -> GoogleDriveSearchDetail:
    try:
        return await reader.search(
            search=GoogleDriveSearch(kind=GoogleDriveFileKind.FOLDER, name=search.strip() or None)
        )
    except TanukiError as error:
        raise ConnectionCheckError() from error
