from collections.abc import Iterator
from datetime import datetime
from hashlib import sha256

from pydantic import TypeAdapter

from tanuki.plugins.integrations.google_drive.api import GoogleApiFile
from tanuki.plugins.integrations.google_drive.client import GoogleDriveClient
from tanuki.plugins.integrations.google_drive.errors import GoogleDriveWatchError
from tanuki.plugins.integrations.google_drive.events import (
    GoogleDriveChange,
    GoogleDriveFileCreated,
    GoogleDriveFileModified,
    GoogleDriveFileMoved,
    GoogleDriveFileRenamed,
)
from tanuki.plugins.integrations.google_drive.models import GoogleDriveSnapshot
from tanuki.schema.base import Schema


class FileState(Schema):
    parent: str | None
    name_hash: str
    modified: datetime | None


STATES = TypeAdapter(dict[str, FileState])


async def children(client: GoogleDriveClient, folder: GoogleApiFile) -> list[GoogleApiFile]:
    files: dict[str, GoogleApiFile] = {}
    pages: set[str] = set()
    async for page in client.file_pages(
        query=f"'{folder.id}' in parents and trashed = false",
        drive=folder.drive_id,
        order_by=None,
        page_size=1000,
    ):
        if page.incomplete_search:
            raise GoogleDriveWatchError("Drive returned an incomplete folder listing")
        if page.next_page_token is not None:
            if page.next_page_token in pages:
                raise GoogleDriveWatchError("Drive repeated a folder page")
            pages.add(page.next_page_token)
        for file in page.files:
            if folder.id in file.parents and not file.trashed:
                files[file.id] = file

    return list(files.values())


def states(files: list[GoogleApiFile]) -> dict[str, FileState]:
    return {
        file.id: FileState(
            parent=file.parents[0] if file.parents else None,
            name_hash=sha256(file.name.encode()).hexdigest(),
            modified=file.modified_time,
        )
        for file in files
    }


def changes(
    snapshot: GoogleDriveSnapshot, files: list[GoogleApiFile], current: dict[str, FileState]
) -> Iterator[tuple[type[GoogleDriveChange], GoogleApiFile]]:
    previous = STATES.validate_python(snapshot.files)
    for file in files:
        before = previous.get(file.id)
        after = current[file.id]
        if before is None:
            if file.created_time is not None and file.created_time >= snapshot.checked_at:
                yield GoogleDriveFileCreated, file
            else:
                yield GoogleDriveFileMoved, file
            continue

        if before.parent != after.parent:
            yield GoogleDriveFileMoved, file
        if before.name_hash != after.name_hash:
            yield GoogleDriveFileRenamed, file
        if (
            before.modified != after.modified
            and before.parent == after.parent
            and before.name_hash == after.name_hash
        ):
            yield GoogleDriveFileModified, file
