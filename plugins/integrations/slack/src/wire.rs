use serde::{Deserialize, Serialize};
use url::Url;

use crate::schema::Challenge;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Envelope {
    UrlVerification { challenge: Challenge },
    EventCallback(Box<Callback>),
    AppRateLimited { api_app_id: String, team_id: String },
}

#[derive(Deserialize)]
pub struct Callback {
    pub api_app_id: String,
    pub team_id: String,
    pub event_id: String,
    pub event: EventBody,
}

#[derive(Deserialize)]
pub struct EventBody {
    #[serde(rename = "type")]
    pub kind: String,
    pub item: Option<ReactionItem>,
    pub reaction: Option<String>,
    pub event_ts: Option<String>,
    pub tokens: Option<RevokedTokens>,
    pub subtype: Option<String>,
    pub user: Option<String>,
    pub bot_id: Option<String>,
    #[serde(default)]
    pub text: String,
    pub ts: Option<String>,
    pub thread_ts: Option<String>,
    pub channel: Option<String>,
    pub channel_type: Option<String>,
    #[serde(default)]
    pub files: Vec<File>,
}

#[derive(Deserialize)]
pub struct ReactionItem {
    #[serde(rename = "type")]
    pub kind: String,
    pub channel: Option<String>,
    pub ts: Option<String>,
}

#[derive(Deserialize)]
pub struct RevokedTokens {
    #[serde(default)]
    pub bot: Vec<String>,
}

#[derive(Deserialize)]
pub struct File {
    pub id: String,
    pub name: Option<String>,
    pub title: Option<String>,
    pub mimetype: Option<String>,
    pub size: Option<u64>,
    pub mode: Option<String>,
    pub file_access: Option<String>,
    pub url_private: Option<String>,
    pub url_private_download: Option<String>,
}

#[derive(Deserialize)]
pub struct FileInfo {
    pub file: File,
}

#[derive(Deserialize)]
pub struct Acknowledged {}

#[derive(Deserialize)]
pub struct TokenRotation {
    pub token: String,
    pub refresh_token: String,
    pub team_id: String,
    pub user_id: String,
    pub exp: i64,
}

#[derive(Deserialize)]
pub struct AppCreation {
    pub app_id: String,
    pub credentials: AppSecrets,
}

#[derive(Deserialize)]
pub struct AppSecrets {
    pub client_id: String,
    pub client_secret: String,
    pub signing_secret: String,
}

#[derive(Deserialize)]
pub struct ManifestUpdate {
    #[serde(default)]
    pub permissions_updated: bool,
}

#[derive(Deserialize)]
pub struct PostedMessage {
    pub ts: String,
}

#[derive(Deserialize)]
pub struct Member {
    #[serde(default)]
    pub is_bot: bool,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub profile: MemberProfile,
}

#[derive(Default, Deserialize)]
pub struct MemberProfile {
    pub email: Option<String>,
}

#[derive(Deserialize)]
pub struct MemberInfo {
    pub user: Member,
}

#[derive(Deserialize)]
pub struct ThreadPage {
    pub messages: Vec<ThreadMessage>,
    #[serde(default)]
    pub response_metadata: Option<PageMetadata>,
}

#[derive(Deserialize)]
pub struct PageMetadata {
    #[serde(default)]
    pub next_cursor: String,
}

#[derive(Serialize, Deserialize)]
pub struct ThreadMessage {
    pub ts: String,
    pub user: Option<String>,
    pub bot_id: Option<String>,
    #[serde(default)]
    pub text: String,
}

#[derive(Deserialize)]
pub struct UploadSlot {
    pub upload_url: Url,
    pub file_id: String,
}

#[derive(Deserialize)]
pub struct UploadedFiles {
    pub files: Vec<UploadedFile>,
}

#[derive(Deserialize)]
pub struct UploadedFile {
    pub id: String,
}
