use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tanuki_plugin::protocol::{PluginConversation, PluginEvent, PluginOccurrence};
use tanuki_plugin::{Refusal, Result};
use uuid::Uuid;

use crate::NAME;
use crate::google::files::{DOCUMENT_TYPE, File};
use crate::schema::GoogleDriveFileListItem;

const PRIVATE_MEMORY: &str = "private";
const MEMORY_ACTOR_LIMIT: usize = 100;

pub const DOCUMENT_CREATED: &str = "google_drive.document.created";
pub const COMMENT_ADDED: &str = "google_drive.comment.added";
pub const FILE_UPLOADED: &str = "google_drive.file.uploaded";
pub const FILE_UPDATED: &str = "google_drive.file.updated";
pub const SYNC_REQUESTED: &str = "google_drive.sync.requested";
pub const SYNC_COMPLETED: &str = "google_drive.sync.completed";
pub const POLL_FAILED: &str = "google_drive.poll.failed";
pub const NOTIFICATION_RECEIVED: &str = "google_drive.notification.received";

pub const FILE_CREATED: &str = "google_drive.file.created";
pub const FILE_MOVED: &str = "google_drive.file.moved";
pub const FILE_MODIFIED: &str = "google_drive.file.modified";
pub const FILE_RENAMED: &str = "google_drive.file.renamed";
pub const COMMENT_CREATED: &str = "google_drive.comment.created";

pub const POLLED: [&str; 4] = [FILE_CREATED, FILE_MOVED, FILE_MODIFIED, FILE_RENAMED];

pub fn keyed(event_type: &str, key: String, data: &impl Serialize) -> Result<PluginEvent> {
    Ok(PluginEvent { key: Some(key), ..unkeyed(event_type, data)? })
}

pub fn unkeyed(event_type: &str, data: &impl Serialize) -> Result<PluginEvent> {
    let data = serde_json::to_value(data).map_err(Refusal::permanent)?;
    let data = data.as_object().cloned().unwrap_or_default();
    Ok(PluginEvent { event_type: event_type.to_owned(), data, ..PluginEvent::default() })
}

#[derive(Serialize)]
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

#[derive(Deserialize)]
pub struct GoogleDocRequested {
    pub binding: BotConnectionVersion,
    pub draft: Value,
    pub source_id: Option<Uuid>,
}

#[derive(Serialize, Deserialize)]
pub struct BotConnectionVersion {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub id: Uuid,
    pub updated_at: DateTime<Utc>,
    pub connection_updated_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct GoogleDocCreated {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub source_id: Option<Uuid>,
    pub document: GoogleDriveFileReference,
    pub folder: String,
    pub created_by: Option<Uuid>,
}

#[derive(Serialize)]
pub struct GoogleDriveCommentAdded {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub file: GoogleDriveFileReference,
    pub comment_id: String,
    pub added_by: Option<Uuid>,
}

#[derive(Serialize)]
pub struct GoogleDriveFileUploaded {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub file: GoogleDriveFileReference,
    pub folder: String,
    pub uploaded_by: Option<Uuid>,
    pub source_id: Option<Uuid>,
}

#[derive(Serialize)]
pub struct GoogleDriveFileUpdated {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub file: GoogleDriveFileReference,
    pub updated_by: Option<Uuid>,
}

impl GoogleDocCreated {
    pub fn event(&self) -> Result<PluginEvent> {
        let GoogleDriveFileReference { id, name, url } = &self.document;
        let link = url.clone().unwrap_or_else(|| format!("https://docs.google.com/document/d/{id}/edit"));
        let result = json!({
            "text": link,
            "data": { "id": id, "name": name, "url": url, "folder": self.folder },
            "files": [{ "provider": NAME, "identifier": id, "name": name, "media_type": DOCUMENT_TYPE }],
        });

        let created = keyed(DOCUMENT_CREATED, document_key(self.connection_id, id), self)?;
        Ok(PluginEvent { result: Some(result), ..created })
    }
}

pub fn document_key(connection_id: Uuid, file_id: &str) -> String {
    format!("{DOCUMENT_CREATED}:{connection_id}:{file_id}")
}

pub fn comment_key(connection_id: Uuid, file_id: &str, comment_id: &str) -> String {
    format!("{COMMENT_ADDED}:{connection_id}:{file_id}:{comment_id}")
}

pub fn upload_key(connection_id: Uuid, file_id: &str) -> String {
    format!("{FILE_UPLOADED}:{connection_id}:{file_id}")
}

pub fn update_key(connection_id: Uuid, file_id: &str, version: &str) -> String {
    format!("{FILE_UPDATED}:{connection_id}:{file_id}:{version}")
}

#[derive(Serialize, Deserialize)]
pub struct GoogleDriveSyncRequested {
    pub connection_id: Uuid,
}

#[derive(Serialize)]
pub struct GoogleDriveSyncCompleted {
    pub connection_id: Uuid,
    pub targets: usize,
}

#[derive(Serialize)]
pub struct GoogleDrivePollFailed {
    pub connection_id: Uuid,
    pub target_id: String,
    pub status_code: Option<u16>,
}

#[derive(Serialize, Deserialize)]
pub struct GoogleDriveNotificationReceived {
    pub connection_id: Uuid,
    pub change: String,
    pub file_id: String,
    pub polled_subscriptions: Option<BTreeSet<Uuid>>,
    pub resource_id: Option<String>,
    pub comment_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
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
    pub fn new(notification: GoogleDriveNotificationReceived, file: File) -> Self {
        Self {
            connection_id: notification.connection_id,
            folder_id: file.folder().map(str::to_owned),
            file_id: file.id,
            drive_id: file.drive_id,
            mime_type: file.mime_type,
            name: file.name,
            resource_id: notification.resource_id,
            comment_id: notification.comment_id,
        }
    }

    pub fn read(event: &PluginOccurrence) -> Result<Option<Self>> {
        match ChangeKind::of_event(&event.event_type) {
            Some(_) => read(event).map(Some),
            None => Ok(None),
        }
    }

    pub fn origin_keys(&self) -> [String; 2] {
        [upload_key(self.connection_id, &self.file_id), document_key(self.connection_id, &self.file_id)]
    }

    pub fn conversation(&self) -> PluginConversation {
        let key = format!("{NAME}:{}:{}", self.connection_id, self.file_id);

        PluginConversation {
            actor_id: format!("{NAME}:{}", self.connection_id),
            memory_actor_id: private_memory_actor(&key),
            key,
            author_bot_id: None,
            starts_turn: true,
            target: None,
        }
    }
}

pub fn read<T: serde::de::DeserializeOwned>(event: &PluginOccurrence) -> Result<T> {
    serde_json::from_value(Value::Object(event.data.clone())).map_err(Refusal::permanent)
}

fn private_memory_actor(conversation_key: &str) -> String {
    let actor = format!("{PRIVATE_MEMORY}-{conversation_key}");

    if actor.chars().count() <= MEMORY_ACTOR_LIMIT {
        return actor;
    }

    format!("{PRIVATE_MEMORY}-{}", hex::encode(Sha256::digest(actor)))
}

pub struct ChangeKind {
    pub event: &'static str,
    pub workspace: &'static str,
}

impl ChangeKind {
    const fn new(event: &'static str, workspace: &'static str) -> Self {
        Self { event, workspace }
    }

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

pub static CHANGES: [ChangeKind; 17] = [
    ChangeKind::new(FILE_CREATED, "google.workspace.drive.file.v3.created"),
    ChangeKind::new(FILE_MOVED, "google.workspace.drive.file.v3.moved"),
    ChangeKind::new(FILE_MODIFIED, "google.workspace.drive.file.v3.contentChanged"),
    ChangeKind::new(FILE_RENAMED, "google.workspace.drive.file.v3.renamed"),
    ChangeKind::new(COMMENT_CREATED, "google.workspace.drive.comment.v3.created"),
    ChangeKind::new("google_drive.comment.edited", "google.workspace.drive.comment.v3.edited"),
    ChangeKind::new("google_drive.comment.resolved", "google.workspace.drive.comment.v3.resolved"),
    ChangeKind::new("google_drive.comment.reopened", "google.workspace.drive.comment.v3.reopened"),
    ChangeKind::new("google_drive.reply.created", "google.workspace.drive.reply.v3.created"),
    ChangeKind::new("google_drive.reply.edited", "google.workspace.drive.reply.v3.edited"),
    ChangeKind::new("google_drive.approval.created", "google.workspace.drive.approval.v3.created"),
    ChangeKind::new("google_drive.approval.completed", "google.workspace.drive.approval.v3.completed"),
    ChangeKind::new("google_drive.approval.cancelled", "google.workspace.drive.approval.v3.cancelled"),
    ChangeKind::new("google_drive.approval.responded", "google.workspace.drive.approval.v3.responded"),
    ChangeKind::new("google_drive.permission.created", "google.workspace.drive.permission.v3.created"),
    ChangeKind::new("google_drive.permission.edited", "google.workspace.drive.permission.v3.edited"),
    ChangeKind::new("google_drive.permission.deleted", "google.workspace.drive.permission.v3.deleted"),
];
