use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::schema::avatar::BotAvatar;
use tanuki::schema::bot::{BotDisplayName, BotName};
use tanuki::{stored_by_name, text};

text!(pub RefreshToken(1..=2048, trim) matching r"^xoxe-[\w.-]+$");
text!(pub TeamId(1..=32) matching r"^[TE][A-Z0-9]+$");
text!(pub AppId(1..=32) matching r"^A[A-Z0-9]+$");
text!(pub ChannelId(1..=32) matching r"^[CDG][A-Z0-9]+$");
text!(pub MessageTimestamp(1..=32) matching r"^\d+\.\d+$");
text!(pub Challenge(1..=128) matching r"^[A-Za-z0-9_-]+$");
text!(pub MessageText(1..=12000, trim));
text!(pub FilePath(1..=1024, trim) matching r"^[^\x00]*$");
text!(pub FileTitle(1..=255, trim));

#[schema]
pub enum SlackAppStatus {
    Pending,
    Created,
    Installed,
    Outdated,
    Failed,
    AwaitingDeletion,
}

stored_by_name!(SlackAppStatus);

impl SlackAppStatus {
    pub fn usable(self) -> bool {
        matches!(self, Self::Installed | Self::Outdated)
    }

    pub fn installable(self) -> bool {
        matches!(self, Self::Created | Self::Outdated)
    }
}

#[schema]
pub struct SlackWorkspaceCreate {
    pub refresh_token: RefreshToken,
}

#[schema]
pub struct SlackWorkspaceDetail {
    pub team_id: String,
    pub user_id: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[schema]
pub struct SlackWorkspaceListItem {
    pub team_id: String,
    pub user_id: String,
    pub created_at: DateTime<Utc>,
    pub removing: bool,
    pub undeleted_apps: Vec<SlackUndeletedAppListItem>,
}

#[schema]
pub struct SlackUndeletedAppListItem {
    pub bot_id: Uuid,
    pub app_id: Option<String>,
    pub failure_reason: Option<String>,
}

#[schema]
pub struct SlackAppCreate {
    pub team_id: TeamId,
}

#[schema]
pub struct SlackBotAppCreate {
    pub bot: BotName,
    #[serde(default)]
    pub team_id: Option<TeamId>,
}

#[schema]
pub struct SlackAppDetail {
    pub team_id: String,
    pub status: SlackAppStatus,
    pub failure_reason: Option<String>,
    pub app_id: Option<String>,
    pub bot_user_id: Option<String>,
    pub install_url: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[schema]
pub struct SlackAvatarPreviewCreate {
    pub display_name: BotDisplayName,
    pub avatar: BotAvatar,
}

#[schema]
pub struct SlackAvatarPreview {
    pub channel_id: String,
    pub thread_ts: Option<String>,
}

#[schema]
pub struct SlackChallengeDetail {
    pub challenge: Challenge,
}

#[schema]
pub struct SlackMessageCreate {
    pub team_id: TeamId,
    pub channel_id: ChannelId,
    #[serde(default)]
    pub thread_ts: Option<MessageTimestamp>,
    pub text: MessageText,
}

#[schema]
pub struct SlackMessageQueued {
    pub team_id: TeamId,
    pub channel_id: ChannelId,
    pub thread_ts: Option<MessageTimestamp>,
}

#[schema]
pub struct SlackFileCreate {
    #[schemars(description = "Path of the file in your workspace, relative to its root")]
    pub path: FilePath,
    #[serde(default)]
    pub title: Option<FileTitle>,
    #[serde(default)]
    #[schemars(description = "A message posted with the file")]
    pub text: Option<MessageText>,
}

#[schema]
pub struct SlackFileSharedDetail {
    pub file_id: String,
    pub name: String,
    pub size: usize,
    pub channel_id: String,
    pub thread_ts: Option<String>,
}
