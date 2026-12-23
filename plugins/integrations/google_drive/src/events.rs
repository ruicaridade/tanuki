use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tanuki::memory::private_memory_actor;
use tanuki::prelude::*;
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::workflow::{WorkflowFile, WorkflowResult};

use crate::NAME;
use crate::google::files::{DOCUMENT_TYPE, File};
use crate::schema::{GoogleDocCreate, GoogleDriveFileListItem};

#[schema]
pub struct GoogleDriveFileReference {
    pub id: String,
    pub name: String,
    pub url: Option<String>,
}

impl From<&GoogleDriveFileListItem> for GoogleDriveFileReference {
    fn from(file: &GoogleDriveFileListItem) -> Self {
        Self { id: file.id.clone(), name: file.name.clone(), url: file.url.clone() }
    }
}

#[event("google_drive.document.requested", is(WriteRequested), starts_workflows = false)]
pub struct GoogleDocRequested {
    pub binding: BotConnectionVersion,
    pub draft: GoogleDocCreate,
    pub source_id: Option<Uuid>,
}

#[event(
    "google_drive.document.created",
    is(BotEvent, WorkflowReceipt),
    trigger_fields(document.id, folder)
)]
pub struct GoogleDocCreated {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    #[serde(default)]
    pub source_id: Option<Uuid>,
    pub document: GoogleDriveFileReference,
    pub folder: String,
    pub created_by: Option<Uuid>,
}

impl GoogleDocCreated {
    pub fn key(connection_id: Uuid, file_id: &str) -> String {
        format!("{}:{connection_id}:{file_id}", Self::NAME)
    }
}

impl WorkflowReceipt for GoogleDocCreated {
    fn workflow_result(&self) -> Result<WorkflowResult> {
        let GoogleDriveFileReference { id, name, url } = &self.document;
        let link = url.clone().unwrap_or_else(|| format!("https://docs.google.com/document/d/{id}/edit"));
        let file = WorkflowFile {
            provider: NAME.to_owned(),
            identifier: id.clone(),
            name: name.clone(),
            media_type: DOCUMENT_TYPE.to_owned(),
        };

        let result = WorkflowResult::text(link).with("id", id)?.with("name", name)?.with("url", url)?;
        Ok(result.with("folder", &self.folder)?.with_file(file))
    }
}

#[event("google_drive.comment.added", is(BotEvent), trigger_fields(file.id))]
pub struct GoogleDriveCommentAdded {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub file: GoogleDriveFileReference,
    pub comment_id: String,
    pub added_by: Option<Uuid>,
}

impl GoogleDriveCommentAdded {
    pub fn key(connection_id: Uuid, file_id: &str, comment_id: &str) -> String {
        format!("{}:{connection_id}:{file_id}:{comment_id}", Self::NAME)
    }
}

#[event("google_drive.file.uploaded", is(BotEvent), trigger_fields(file.id, folder))]
pub struct GoogleDriveFileUploaded {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub file: GoogleDriveFileReference,
    pub folder: String,
    pub uploaded_by: Option<Uuid>,
    #[serde(default)]
    pub source_id: Option<Uuid>,
}

impl GoogleDriveFileUploaded {
    pub fn key(connection_id: Uuid, file_id: &str) -> String {
        format!("{}:{connection_id}:{file_id}", Self::NAME)
    }
}

#[event("google_drive.file.updated", is(BotEvent), trigger_fields(file.id))]
pub struct GoogleDriveFileUpdated {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub file: GoogleDriveFileReference,
    pub updated_by: Option<Uuid>,
}

impl GoogleDriveFileUpdated {
    pub fn key(connection_id: Uuid, file_id: &str, version: &str) -> String {
        format!("{}:{connection_id}:{file_id}:{version}", Self::NAME)
    }
}

#[event("google_drive.sync.requested")]
pub struct GoogleDriveSyncRequested {
    pub connection_id: Uuid,
}

#[event("google_drive.sync.completed", trigger_fields(targets))]
pub struct GoogleDriveSyncCompleted {
    pub connection_id: Uuid,
    pub targets: usize,
}

#[event("google_drive.poll.failed")]
pub struct GoogleDrivePollFailed {
    pub connection_id: Uuid,
    pub target_id: String,
    pub status_code: Option<u16>,
}

#[event("google_drive.notification.received", trigger_fields(change, file_id))]
pub struct GoogleDriveNotificationReceived {
    pub connection_id: Uuid,
    pub change: String,
    pub file_id: String,
    #[serde(default)]
    pub polled_subscriptions: Option<BTreeSet<Uuid>>,
    #[serde(default)]
    pub resource_id: Option<String>,
    #[serde(default)]
    pub comment_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Change {
    pub connection_id: Uuid,
    pub file_id: String,
    pub folder_id: Option<String>,
    pub drive_id: Option<String>,
    pub mime_type: String,
    pub name: String,
    pub resource_id: Option<String>,
    pub comment_id: Option<String>,
}

impl Change {
    pub fn new(notification: &GoogleDriveNotificationReceived, file: File) -> Self {
        Self {
            connection_id: notification.connection_id,
            folder_id: file.folder().map(str::to_owned),
            file_id: file.id,
            drive_id: file.drive_id,
            mime_type: file.mime_type,
            name: file.name,
            resource_id: notification.resource_id.clone(),
            comment_id: notification.comment_id.clone(),
        }
    }

    fn conversation_key(&self) -> String {
        format!("{NAME}:{}:{}", self.connection_id, self.file_id)
    }
}

pub trait DriveChange: Send + Sync {
    fn change(&self) -> &Change;
}

pub struct ChangeKind {
    pub event: &'static str,
    pub workspace: &'static str,
    pub report: fn(Change) -> Occurrence,
}

impl ChangeKind {
    pub fn of_event(name: &str) -> Option<&'static Self> {
        CHANGES.iter().find(|kind| kind.event == name)
    }

    pub fn of_workspace(name: &str) -> Option<&'static Self> {
        CHANGES.iter().find(|kind| kind.workspace == name)
    }

    pub fn polled(&self) -> bool {
        POLLED.contains(&self.event)
    }
}

macro_rules! changes {
    ($($event:ident: $name:literal from $workspace:literal),+ $(,)?) => {
        $(
            #[event($name, is(Conversational, DriveChange))]
            pub struct $event {
                #[serde(flatten)]
                pub change: Change,
            }

            impl DriveChange for $event {
                fn change(&self) -> &Change {
                    &self.change
                }
            }

            impl Conversational for $event {
                fn conversation_key(&self) -> String {
                    self.change.conversation_key()
                }

                fn actor_id(&self) -> String {
                    format!("{NAME}:{}", self.change.connection_id)
                }

                fn memory_actor_id(&self) -> String {
                    private_memory_actor(&[&self.change.conversation_key()])
                }
            }
        )+

        pub static CHANGES: &[ChangeKind] = &[$(
            ChangeKind {
                event: $name,
                workspace: concat!("google.workspace.drive.", $workspace),
                report: |change| $event { change }.into_occurrence(),
            }
        ),+];
    };
}

changes! {
    GoogleDriveFileCreated: "google_drive.file.created" from "file.v3.created",
    GoogleDriveFileMoved: "google_drive.file.moved" from "file.v3.moved",
    GoogleDriveFileModified: "google_drive.file.modified" from "file.v3.contentChanged",
    GoogleDriveFileRenamed: "google_drive.file.renamed" from "file.v3.renamed",
    GoogleDriveCommentCreated: "google_drive.comment.created" from "comment.v3.created",
    GoogleDriveCommentEdited: "google_drive.comment.edited" from "comment.v3.edited",
    GoogleDriveCommentResolved: "google_drive.comment.resolved" from "comment.v3.resolved",
    GoogleDriveCommentReopened: "google_drive.comment.reopened" from "comment.v3.reopened",
    GoogleDriveReplyCreated: "google_drive.reply.created" from "reply.v3.created",
    GoogleDriveReplyEdited: "google_drive.reply.edited" from "reply.v3.edited",
    GoogleDriveApprovalCreated: "google_drive.approval.created" from "approval.v3.created",
    GoogleDriveApprovalCompleted: "google_drive.approval.completed" from "approval.v3.completed",
    GoogleDriveApprovalCancelled: "google_drive.approval.cancelled" from "approval.v3.cancelled",
    GoogleDriveApprovalResponded: "google_drive.approval.responded" from "approval.v3.responded",
    GoogleDrivePermissionCreated: "google_drive.permission.created" from "permission.v3.created",
    GoogleDrivePermissionEdited: "google_drive.permission.edited" from "permission.v3.edited",
    GoogleDrivePermissionDeleted: "google_drive.permission.deleted" from "permission.v3.deleted",
}

pub const POLLED: [&str; 4] = [
    GoogleDriveFileCreated::NAME,
    GoogleDriveFileMoved::NAME,
    GoogleDriveFileModified::NAME,
    GoogleDriveFileRenamed::NAME,
];
