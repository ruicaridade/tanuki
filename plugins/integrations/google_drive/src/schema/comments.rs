use chrono::{DateTime, Utc};
use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::schema::text::text;
use crate::schema::{GoogleDriveFileListItem, GoogleId, ID};

const CURSOR: &str = "Where to go on from, as next_comment_cursor or next_cursor gives it";

text!(pub CommentCursor(1..=2006) matching r"^(embedded:[0-9]{1,9}|drive:[^\s]{1,2000})$");
text!(pub CommentText(1..=4000));

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GoogleDriveCommentKind {
    DriveComment,
    Comment,
    Note,
    Annotation,
    Suggestion,
}

#[derive(Debug, Serialize)]
pub struct GoogleDriveReply {
    pub author: Option<String>,
    pub text: String,
    pub created_at: Option<DateTime<Utc>>,
    pub action: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct GoogleDriveComment {
    pub id: String,
    pub kind: GoogleDriveCommentKind,
    pub author: Option<String>,
    pub text: String,
    pub created_at: Option<DateTime<Utc>>,
    pub quoted: Option<String>,
    pub location: Option<String>,
    pub resolved: Option<bool>,
    pub status: Option<String>,
    pub replies: Vec<GoogleDriveReply>,
}

impl GoogleDriveComment {
    pub fn new(id: String, kind: GoogleDriveCommentKind, text: String) -> Self {
        Self {
            id,
            kind,
            author: None,
            text,
            created_at: None,
            quoted: None,
            location: None,
            resolved: None,
            status: None,
            replies: Vec::new(),
        }
    }
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GoogleDriveCommentsRead {
    #[schemars(description = ID)]
    pub file: GoogleId,
    #[schemars(description = CURSOR)]
    pub cursor: Option<CommentCursor>,
}

#[derive(Serialize)]
pub struct GoogleDriveCommentPage {
    pub file: GoogleDriveFileListItem,
    pub comments: Vec<GoogleDriveComment>,
    pub next_cursor: Option<String>,
    pub notices: Vec<String>,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GoogleDriveCommentCreate {
    #[schemars(description = ID)]
    pub file: GoogleId,
    pub text: CommentText,
}

#[derive(Serialize)]
pub struct GoogleDriveCommentDetail {
    pub id: String,
    pub file: GoogleDriveFileListItem,
}

#[derive(Serialize)]
pub struct GoogleDriveWatchListItem {
    pub subscription_id: Uuid,
    pub state: String,
    pub expires_at: Option<DateTime<Utc>>,
}
