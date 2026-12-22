from typing import ClassVar
from uuid import UUID

from tanuki.plugins.integrations.google_drive.events import (
    GoogleDocCreated,
    GoogleDriveCommentAdded,
    GoogleDriveFileReference,
    GoogleDriveFileUpdated,
    GoogleDriveFileUploaded,
)
from tanuki.plugins.integrations.google_drive.proto import GoogleDriveReadProtocol, GoogleDriveWriteProtocol
from tanuki.plugins.integrations.google_drive.schema import (
    PLUGIN_NAME,
    GoogleDocCreate,
    GoogleDriveCommentCreate,
    GoogleDriveCommentDetail,
    GoogleDriveCommentPage,
    GoogleDriveCommentsRead,
    GoogleDriveFileDetail,
    GoogleDriveFileDownload,
    GoogleDriveFileDownloadDetail,
    GoogleDriveFileListItem,
    GoogleDriveFileRead,
    GoogleDriveFileUpdate,
    GoogleDriveFileUpload,
    GoogleDriveSearch,
    GoogleDriveSearchDetail,
    GoogleDriveWatchListItem,
    GoogleSharedDriveListItem,
    WordEdit,
    WordEditDetail,
)
from tanuki.plugins.integrations.google_drive.watches import GoogleDriveWatchService
from tanuki.tools.base import Tool, ToolContext, tool


class GoogleDriveReadTool(Tool):
    external_write = False
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, service: GoogleDriveReadProtocol) -> None:
        self.service = service

    @tool(
        "Edit a workspace DOCX into a new local copy. Specify exact plain text, replacement and expected "
        "count (default one). Matches across styled runs, including tables and headers. Skips fields and "
        "pending revisions. Use tracked=false to fill a template. Upload the result separately.",
        external_write=True,
        requires_workspace=True,
    )
    async def edit_word_copy(self, edit: WordEdit, context: ToolContext) -> WordEditDetail:
        return await self.service.edit_word(
            edit=edit, workspace=context.workspace, author=context.bot.display_name
        )

    @tool("List the Google shared drives you can use.")
    async def list_google_shared_drives(self) -> list[GoogleSharedDriveListItem]:
        return await self.service.list_drives()

    @tool(
        "Search Google Drive by words in file names and contents, name, kind, folder or shared drive. "
        "Without words, returns the most recently modified files first; with a folder alone, lists it."
    )
    async def search_google_drive(self, search: GoogleDriveSearch) -> GoogleDriveSearchDetail:
        return await self.service.search(search=search)

    @tool(
        "Read a Google Drive file as text with every comment, reply, note and suggestion: Google Docs, "
        "Sheets (every sheet, with row numbers and column letters) and Slides (with speaker notes), Word, "
        "Excel and PowerPoint files, PDFs and text files, with headers, footers and footnotes. In the text, "
        "<ins> and <del> mark suggested or tracked insertions and deletions, including table rows and "
        "cells, <format> suggested or tracked formatting changes (its change attribute says what changes) "
        "and ¶ an inserted or deleted paragraph break, with their author and date when the file records "
        "them; <textbox> holds a text box's contents; Excel's tracked changes come last. "
        '<comment id="..."> marks the text a comment is anchored to, and a Google Doc suggestion\'s '
        "discussion comes as a comment of kind suggestion. Comments come with the first part, "
        "and when there are more, read_google_drive_comments gives the rest from next_comment_cursor. "
        "Long files come in parts, so pass next_offset to go on. Notices say what Google withheld."
    )
    async def read_google_drive_file(self, read: GoogleDriveFileRead) -> GoogleDriveFileDetail:
        return await self.service.read(read=read)

    @tool(
        "Read a Google Drive file's comments, notes and annotations without its text, or more of them from "
        "next_comment_cursor or next_cursor. Notices say what couldn't be read."
    )
    async def read_google_drive_comments(self, read: GoogleDriveCommentsRead) -> GoogleDriveCommentPage:
        return await self.service.comments(read=read)

    @tool(
        "Save a Google Drive file into your workspace, to work on it with your shell or send it to someone. "
        "Google Docs, Sheets and Slides are saved as Word, Excel and PowerPoint files, or as PDF.",
        requires_workspace=True,
    )
    async def download_google_drive_file(
        self, download: GoogleDriveFileDownload, context: ToolContext
    ) -> GoogleDriveFileDownloadDetail:
        return await self.service.download(download=download, workspace=context.workspace)


class GoogleDriveWatchTool(Tool):
    external_write = False
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, watches: GoogleDriveWatchService) -> None:
        self.watches = watches

    @tool(
        "Check which Drive subscriptions are active and when push subscriptions expire. "
        "Polling starts after the first successful scan. STALE means recent scans have not succeeded."
    )
    async def list_google_drive_watches(self, context: ToolContext) -> list[GoogleDriveWatchListItem]:
        return await self.watches.status(bot=context.bot)


class GoogleDriveWriteTool(Tool):
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, service: GoogleDriveWriteProtocol, connection_id: UUID) -> None:
        self.service = service
        self.connection_id = connection_id

    @tool(
        "Upload a file from your workspace to a Google Drive folder, optionally converting it to a Google "
        "Doc, Sheet or Slides. Upload only when someone asks.",
        requires_workspace=True,
    )
    async def upload_google_drive_file(
        self, upload: GoogleDriveFileUpload, context: ToolContext
    ) -> GoogleDriveFileListItem:
        uploaded = await self.service.upload(upload=upload, workspace=context.workspace)

        await context.events.emit(
            event=GoogleDriveFileUploaded(
                key=f"{GoogleDriveFileUploaded.type}:{self.connection_id}:{uploaded.id}",
                bot_id=context.bot.id,
                connection_id=self.connection_id,
                file=_reference(file=uploaded),
                folder=upload.folder,
                uploaded_by=context.initiator_user_id,
                source_id=context.origin.id if context.origin else None,
            )
        )
        return uploaded

    @tool(
        "Replace a Google Drive file's contents with a file from your workspace, keeping its link, sharing "
        "and comments, and adding a version to its history. Replace only when someone asks.",
        requires_workspace=True,
    )
    async def update_google_drive_file(
        self, update: GoogleDriveFileUpdate, context: ToolContext
    ) -> GoogleDriveFileListItem:
        updated = await self.service.update(update=update, workspace=context.workspace)

        await context.events.emit(
            event=GoogleDriveFileUpdated(
                key=(
                    f"{GoogleDriveFileUpdated.type}:{self.connection_id}:{updated.id}:{updated.version}"
                    if updated.version is not None
                    else None
                ),
                bot_id=context.bot.id,
                connection_id=self.connection_id,
                file=_reference(file=updated),
                updated_by=context.initiator_user_id,
            )
        )
        return updated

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
                document=_reference(file=document),
                folder=create.folder,
                created_by=context.initiator_user_id,
                source_id=context.origin.id if context.origin else None,
            )
        )
        return document

    @tool(
        "Post a comment on the whole Google Drive file. It is visible to others with access and cannot "
        "be anchored to a passage. Quote the relevant text or cite its location. Only post when the "
        "user or saved workflow explicitly asks for comments on the file."
    )
    async def add_google_drive_comment(
        self, comment: GoogleDriveCommentCreate, context: ToolContext
    ) -> GoogleDriveCommentDetail:
        created = await self.service.add_comment(comment=comment)

        await context.events.emit(
            event=GoogleDriveCommentAdded(
                key=f"{GoogleDriveCommentAdded.type}:{self.connection_id}:{created.file.id}:{created.id}",
                bot_id=context.bot.id,
                connection_id=self.connection_id,
                file=_reference(file=created.file),
                comment_id=created.id,
                added_by=context.initiator_user_id,
            )
        )
        return created


def _reference(file: GoogleDriveFileListItem) -> GoogleDriveFileReference:
    return GoogleDriveFileReference(id=file.id, name=file.name, url=file.url)
