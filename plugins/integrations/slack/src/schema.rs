use chrono::{DateTime, Utc};
use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::encode::IsNull;
use sqlx::error::BoxDynError;
use sqlx::postgres::{PgArgumentBuffer, PgTypeInfo, PgValueRef};
use sqlx::{Decode, Encode, Postgres, Type};
use uuid::Uuid;

use crate::avatar::BotAvatar;
use crate::text::text;

text!(RefreshToken(1..=2048, trim: true) matching r"^xoxe-[\w.-]+$");
text!(TeamId(1..=32, trim: false) matching r"^[TE][A-Z0-9]+$");
text!(AppId(1..=32, trim: false) matching r"^A[A-Z0-9]+$");
text!(BotToken(1..=512, trim: true) matching r"^xoxb-[\w-]+$");
text!(AppToken(1..=512, trim: true) matching r"^xapp-[\w-]+$");
text!(BotName(1..=32, trim: false) matching r"^[a-z][a-z0-9_]{0,31}$");
text!(BotDisplayName(1..=35, trim: true));

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema, strum::Display, strum::EnumString,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
pub enum SlackAppStatus {
    Pending,
    Created,
    Installed,
    Outdated,
    Failed,
    AwaitingDeletion,
}

impl SlackAppStatus {
    pub fn usable(self) -> bool {
        matches!(self, Self::Installed | Self::Outdated)
    }
}

impl Type<Postgres> for SlackAppStatus {
    fn type_info() -> PgTypeInfo {
        <str as Type<Postgres>>::type_info()
    }

    fn compatible(info: &PgTypeInfo) -> bool {
        <str as Type<Postgres>>::compatible(info)
    }
}

impl Encode<'_, Postgres> for SlackAppStatus {
    fn encode_by_ref(&self, buffer: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        <String as Encode<Postgres>>::encode_by_ref(&self.to_string(), buffer)
    }
}

impl<'r> Decode<'r, Postgres> for SlackAppStatus {
    fn decode(value: PgValueRef<'r>) -> Result<Self, BoxDynError> {
        Ok(<&str as Decode<Postgres>>::decode(value)?.parse()?)
    }
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct SlackWorkspaceCreate {
    pub refresh_token: RefreshToken,
}

#[derive(Serialize)]
pub struct SlackWorkspaceDetail {
    pub team_id: String,
    pub user_id: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct SlackWorkspaceListItem {
    pub team_id: String,
    pub user_id: String,
    pub created_at: DateTime<Utc>,
    pub removing: bool,
    pub unreachable_apps: usize,
    pub undeleted_apps: Vec<SlackUndeletedAppListItem>,
}

#[derive(Serialize)]
pub struct SlackUndeletedAppListItem {
    pub bot_id: Uuid,
    pub app_id: Option<String>,
    pub failure_reason: Option<String>,
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct SlackAppCreate {
    pub team_id: TeamId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlackBotTokenUpdate {
    pub bot_token: BotToken,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlackAppTokenUpdate {
    pub app_token: AppToken,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct SlackBotAppCreate {
    pub bot: BotName,
    #[serde(default)]
    pub team_id: Option<TeamId>,
}

#[derive(Serialize)]
pub struct SlackAppDetail {
    pub team_id: String,
    pub status: SlackAppStatus,
    pub failure_reason: Option<String>,
    pub app_id: Option<String>,
    pub bot_user_id: Option<String>,
    pub needs_app_token: bool,
    pub connected_at: Option<DateTime<Utc>>,
    pub connection_error: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct SlackConnectedApp {
    #[serde(flatten)]
    pub app: SlackAppDetail,
    pub dashboard_url: Option<String>,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct SlackAvatarPreviewCreate {
    pub display_name: BotDisplayName,
    pub avatar: BotAvatar,
}

#[derive(Serialize)]
pub struct SlackAvatarPreview {
    pub channel_id: String,
    pub thread_ts: Option<String>,
}
