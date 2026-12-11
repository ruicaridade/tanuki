from typing import ClassVar
from uuid import UUID

from tanuki.plugins.google_drive.events import (
    GoogleDocCreated,
    GoogleDriveCommentAdded,
    GoogleDriveFileReference,
)
from tanuki.plugins.google_drive.schema import (
    PLUGIN_NAME,
    GoogleDocCreate,
    GoogleDriveCommentCreate,
    GoogleDriveCommentDetail,
    GoogleDriveFileDetail,
    GoogleDriveFileListItem,
    GoogleDriveFileRead,
    GoogleDriveSearch,
    GoogleSharedDriveListItem,
)
from tanuki.plugins.google_drive.service import GoogleDriveService
from tanuki.tools.base import Tool, ToolContext, tool


class GoogleDriveReadTool(Tool):
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, service: GoogleDriveService) -> None:
        self.service = service

    @tool("List the Google shared drives you can use.")
    async def list_google_shared_drives(self) -> list[GoogleSharedDriveListItem]:
        return await self.service.list_drives()

    @tool(
        "Search Google Drive by words in file names and contents, name, kind, folder or shared drive. "
        "Without words, returns the most recently modified files first; with a folder alone, lists it."
    )
    async def search_google_drive(self, search: GoogleDriveSearch) -> list[GoogleDriveFileListItem]:
        return await self.service.search(search=search)

    @tool(
        "Read a Google Drive file as text: Docs as Markdown, a spreadsheet's first sheet as CSV, Slides "
        "as plain text, and text files as they are. Long files come in parts; pass next_offset to go on."
    )
    async def read_google_drive_file(self, read: GoogleDriveFileRead) -> GoogleDriveFileDetail:
        return await self.service.read(read=read)


class GoogleDriveWriteTool(Tool):
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, service: GoogleDriveService, connection_id: UUID) -> None:
        self.service = service
        self.connection_id = connection_id

    @tool("Create a Google Doc from Markdown in a folder. Create documents only when someone asks.")
    async def create_google_doc(
        self, create: GoogleDocCreate, context: ToolContext
    ) -> GoogleDriveFileListItem:
        document = await self.service.create_document(create=create)

        await context.events.emit(
            event=GoogleDocCreated(
                key=f"{GoogleDocCreated.type}:{self.connection_id}:{document.id}",
                bot_id=context.bot.id,
                connection_id=self.connection_id,
                document=GoogleDriveFileReference(id=document.id, name=document.name, url=document.url),
                folder=create.folder,
                created_by=context.initiator_user_id,
            )
        )
        return document

    @tool("Add a comment to a Google Drive file. Comment only when someone asks.")
    async def add_google_drive_comment(
        self, comment: GoogleDriveCommentCreate, context: ToolContext
    ) -> GoogleDriveCommentDetail:
        created = await self.service.add_comment(comment=comment)

        await context.events.emit(
            event=GoogleDriveCommentAdded(
                key=f"{GoogleDriveCommentAdded.type}:{self.connection_id}:{created.file.id}:{created.id}",
                bot_id=context.bot.id,
                connection_id=self.connection_id,
                file=GoogleDriveFileReference(
                    id=created.file.id, name=created.file.name, url=created.file.url
                ),
                comment_id=created.id,
                added_by=context.initiator_user_id,
            )
        )
        return created
