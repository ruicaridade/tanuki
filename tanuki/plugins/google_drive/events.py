from typing import ClassVar
from uuid import UUID

from tanuki.schema.base import Schema
from tanuki.schema.events.base import Event


class GoogleDriveFileReference(Schema):
    id: str
    name: str
    url: str | None


class GoogleDocCreated(Event):
    type: ClassVar[str] = "google_drive.document.created"

    bot_id: UUID
    connection_id: UUID
    document: GoogleDriveFileReference
    folder: str
    created_by: UUID | None


class GoogleDriveCommentAdded(Event):
    type: ClassVar[str] = "google_drive.comment.added"

    bot_id: UUID
    connection_id: UUID
    file: GoogleDriveFileReference
    comment_id: str
    added_by: UUID | None


class GoogleDriveFileUploaded(Event):
    type: ClassVar[str] = "google_drive.file.uploaded"

    bot_id: UUID
    connection_id: UUID
    file: GoogleDriveFileReference
    folder: str
    uploaded_by: UUID | None


class GoogleDriveFileUpdated(Event):
    type: ClassVar[str] = "google_drive.file.updated"

    bot_id: UUID
    connection_id: UUID
    file: GoogleDriveFileReference
    updated_by: UUID | None
