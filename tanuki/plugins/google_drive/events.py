from typing import ClassVar, override
from uuid import UUID

from tanuki.lib.memory import private_memory_actor
from tanuki.plugins.google_drive.schema import GoogleDocCreate
from tanuki.schema.base import Schema
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.workflow import WorkflowFile, WorkflowReceipt, WorkflowResult, WorkflowWriteRequested


class GoogleDriveFileReference(Schema):
    id: str
    name: str
    url: str | None


class GoogleDocRequested(WorkflowWriteRequested):
    type: ClassVar[str] = "google_drive.document.requested"
    draft: GoogleDocCreate
    source_id: UUID | None


class GoogleDocCreated(WorkflowReceipt):
    type: ClassVar[str] = "google_drive.document.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("document.id", "folder")

    connection_id: UUID
    source_id: UUID | None = None
    document: GoogleDriveFileReference
    folder: str
    created_by: UUID | None

    @override
    def workflow_result(self) -> WorkflowResult:
        return WorkflowResult(
            text=self.document.url or f"https://docs.google.com/document/d/{self.document.id}/edit",
            data={
                "id": self.document.id,
                "name": self.document.name,
                "url": self.document.url,
                "folder": self.folder,
            },
            files=(
                WorkflowFile(
                    provider="google_drive",
                    identifier=self.document.id,
                    name=self.document.name,
                    media_type="application/vnd.google-apps.document",
                ),
            ),
        )


class GoogleDriveCommentAdded(Event):
    type: ClassVar[str] = "google_drive.comment.added"
    trigger_fields: ClassVar[tuple[str, ...]] = ("file.id",)

    bot_id: UUID
    connection_id: UUID
    file: GoogleDriveFileReference
    comment_id: str
    added_by: UUID | None


class GoogleDriveFileUploaded(Event):
    type: ClassVar[str] = "google_drive.file.uploaded"
    trigger_fields: ClassVar[tuple[str, ...]] = ("file.id", "folder")

    bot_id: UUID
    connection_id: UUID
    file: GoogleDriveFileReference
    folder: str
    uploaded_by: UUID | None
    source_id: UUID | None = None


class GoogleDriveFileUpdated(Event):
    type: ClassVar[str] = "google_drive.file.updated"
    trigger_fields: ClassVar[tuple[str, ...]] = ("file.id",)

    bot_id: UUID
    connection_id: UUID
    file: GoogleDriveFileReference
    updated_by: UUID | None


class GoogleDriveSyncRequested(Event):
    type: ClassVar[str] = "google_drive.sync.requested"

    connection_id: UUID


class GoogleDriveSyncCompleted(Event):
    type: ClassVar[str] = "google_drive.sync.completed"
    trigger_fields: ClassVar[tuple[str, ...]] = ("targets",)

    connection_id: UUID
    targets: int


class GoogleDrivePollFailed(Event):
    type: ClassVar[str] = "google_drive.poll.failed"

    connection_id: UUID
    target_id: str
    status_code: int | None


class GoogleDriveNotificationReceived(Event):
    type: ClassVar[str] = "google_drive.notification.received"
    trigger_fields: ClassVar[tuple[str, ...]] = ("change", "file_id")

    connection_id: UUID
    change: str
    file_id: str
    polled_subscriptions: frozenset[UUID] | None = None
    resource_id: str | None = None
    comment_id: str | None = None


class GoogleDriveChange(Conversational):
    connection_id: UUID
    file_id: str
    folder_id: str | None
    drive_id: str | None
    mime_type: str
    name: str
    resource_id: str | None
    comment_id: str | None

    @property
    @override
    def conversation_key(self) -> str:
        return f"google_drive:{self.connection_id}:{self.file_id}"

    @property
    @override
    def actor_id(self) -> str:
        return f"google_drive:{self.connection_id}"

    @property
    @override
    def memory_actor_id(self) -> str:
        return private_memory_actor(self.conversation_key)

    @property
    @override
    def author_bot_id(self) -> UUID | None:
        return None


class GoogleDriveFileCreated(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.file.created"


class GoogleDriveFileMoved(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.file.moved"


class GoogleDriveFileModified(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.file.modified"


class GoogleDriveFileRenamed(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.file.renamed"


class GoogleDriveCommentCreated(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.comment.created"


class GoogleDriveCommentEdited(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.comment.edited"


class GoogleDriveCommentResolved(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.comment.resolved"


class GoogleDriveCommentReopened(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.comment.reopened"


class GoogleDriveReplyCreated(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.reply.created"


class GoogleDriveReplyEdited(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.reply.edited"


class GoogleDriveApprovalCreated(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.approval.created"


class GoogleDriveApprovalCompleted(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.approval.completed"


class GoogleDriveApprovalCancelled(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.approval.cancelled"


class GoogleDriveApprovalResponded(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.approval.responded"


class GoogleDrivePermissionCreated(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.permission.created"


class GoogleDrivePermissionEdited(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.permission.edited"


class GoogleDrivePermissionDeleted(GoogleDriveChange):
    type: ClassVar[str] = "google_drive.permission.deleted"


DRIVE_CHANGES: dict[str, type[GoogleDriveChange]] = {
    "google.workspace.drive.file.v3.created": GoogleDriveFileCreated,
    "google.workspace.drive.file.v3.moved": GoogleDriveFileMoved,
    "google.workspace.drive.file.v3.contentChanged": GoogleDriveFileModified,
    "google.workspace.drive.file.v3.renamed": GoogleDriveFileRenamed,
    "google.workspace.drive.comment.v3.created": GoogleDriveCommentCreated,
    "google.workspace.drive.comment.v3.edited": GoogleDriveCommentEdited,
    "google.workspace.drive.comment.v3.resolved": GoogleDriveCommentResolved,
    "google.workspace.drive.comment.v3.reopened": GoogleDriveCommentReopened,
    "google.workspace.drive.reply.v3.created": GoogleDriveReplyCreated,
    "google.workspace.drive.reply.v3.edited": GoogleDriveReplyEdited,
    "google.workspace.drive.approval.v3.created": GoogleDriveApprovalCreated,
    "google.workspace.drive.approval.v3.completed": GoogleDriveApprovalCompleted,
    "google.workspace.drive.approval.v3.cancelled": GoogleDriveApprovalCancelled,
    "google.workspace.drive.approval.v3.responded": GoogleDriveApprovalResponded,
    "google.workspace.drive.permission.v3.created": GoogleDrivePermissionCreated,
    "google.workspace.drive.permission.v3.edited": GoogleDrivePermissionEdited,
    "google.workspace.drive.permission.v3.deleted": GoogleDrivePermissionDeleted,
}
WORKSPACE_TYPES = {event.type: name for name, event in DRIVE_CHANGES.items()}

POLL_TYPES = (
    GoogleDriveFileCreated.type,
    GoogleDriveFileMoved.type,
    GoogleDriveFileModified.type,
    GoogleDriveFileRenamed.type,
)
