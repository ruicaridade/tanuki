use std::sync::LazyLock;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use chrono::{DateTime, Utc};
use regex::Regex;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tanuki::prelude::*;

use crate::errors::NotificationError;
use crate::events::{ChangeKind, GoogleDriveNotificationReceived, GoogleDriveSyncRequested};
use crate::schema::GoogleId;

const LIFECYCLE: &str = "google.workspace.events.subscription.";

static SOURCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^//workspaceevents\.googleapis\.com/subscriptions/[^/]+$").expect("the pattern is valid")
});

#[derive(Deserialize)]
pub struct Push {
    pub subscription: String,
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    attributes: Attributes,
    #[serde(default)]
    data: String,
}

#[derive(Deserialize)]
struct Attributes {
    #[serde(rename = "ce-id")]
    id: String,
    #[serde(rename = "ce-source")]
    source: String,
    #[serde(rename = "ce-type")]
    change: String,
    #[serde(rename = "ce-time")]
    occurred_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct Reported {
    file: Option<ReportedFile>,
    comment: Option<Resource>,
    reply: Option<Resource>,
    approval: Option<Resource>,
    #[serde(default)]
    permission: Vec<Resource>,
}

#[derive(Deserialize)]
struct ReportedFile {
    id: GoogleId,
}

#[derive(Deserialize)]
struct Resource {
    #[serde(alias = "approvalId")]
    id: String,
    #[serde(alias = "fileId", alias = "targetFileId")]
    file_id: GoogleId,
    #[serde(alias = "commentId")]
    comment_id: Option<String>,
}

impl Push {
    pub fn read(body: &[u8]) -> Result<Self, NotificationError> {
        let push: Self = serde_json::from_slice(body).map_err(|_| NotificationError)?;
        let Attributes { id, source, .. } = &push.message.attributes;

        if id.is_empty() || !SOURCE.is_match(source) {
            return Err(NotificationError);
        }

        Ok(push)
    }

    pub fn events(self, connection_id: Uuid) -> Result<Vec<Occurrence>, NotificationError> {
        let Attributes { id, change, occurred_at, .. } = self.message.attributes;
        let identity = format!("{connection_id}:{id}:{change}");

        if change.starts_with(LIFECYCLE) {
            let key = format!("google_drive.lifecycle:{}", digest(&identity));
            let requested = GoogleDriveSyncRequested { connection_id }.draft().keyed(key);
            return Ok(vec![requested.into_occurrence()]);
        }

        if ChangeKind::of_workspace(&change).is_none() {
            return Ok(Vec::new());
        }

        let data = BASE64_STANDARD.decode(self.message.data).map_err(|_| NotificationError)?;
        let reported: Reported = serde_json::from_slice(&data).map_err(|_| NotificationError)?;
        let resources = reported.resources(&change).ok_or(NotificationError)?;

        let events = resources.into_iter().map(|resource| {
            let key = digest(&format!("{identity}:{}:{}", resource.file_id, resource.id));
            let received = GoogleDriveNotificationReceived {
                connection_id,
                change: change.clone(),
                file_id: resource.file_id.into_inner(),
                polled_subscriptions: None,
                resource_id: Some(resource.id),
                comment_id: resource.comment_id,
            };
            let received = received.draft().keyed(format!("google_drive.notification:{key}"));
            received.occurred_at(occurred_at).into_occurrence()
        });
        Ok(events.collect())
    }
}

impl Reported {
    fn resources(self, change: &str) -> Option<Vec<Resource>> {
        let kind = change.strip_prefix("google.workspace.drive.")?.split('.').next()?;

        match kind {
            "file" => {
                let ReportedFile { id } = self.file?;
                Some(vec![Resource { id: id.to_string(), file_id: id, comment_id: None }])
            }
            "comment" => {
                let comment = self.comment?;
                Some(vec![Resource { comment_id: Some(comment.id.clone()), ..comment }])
            }
            "reply" => Some(vec![self.reply?]),
            "approval" => Some(vec![self.approval?]),
            "permission" => Some(self.permission).filter(|resources| !resources.is_empty()),
            _ => None,
        }
    }
}

fn digest(identity: &str) -> String {
    hex::encode(Sha256::digest(identity))
}
