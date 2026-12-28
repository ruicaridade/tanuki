use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SocketMessage {
    Hello {
        connection_info: ConnectionInfo,
        #[serde(default)]
        debug_info: DebugInfo,
    },
    Disconnect {
        reason: String,
    },
    EventsApi {
        envelope_id: String,
        payload: Payload,
    },
    Interactive {
        envelope_id: String,
    },
    SlashCommands {
        envelope_id: String,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
pub struct ConnectionInfo {
    pub app_id: String,
}

#[derive(Default, Deserialize)]
pub struct DebugInfo {
    pub approximate_connection_time: Option<u64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum Payload {
    Event(Box<Callback>),
    Unread(IgnoredAny),
}

#[derive(Serialize)]
pub struct Acknowledgement<'a> {
    pub envelope_id: &'a str,
}

#[derive(Clone, Deserialize)]
pub struct Callback {
    pub api_app_id: String,
    pub team_id: String,
    pub event_id: String,
    pub event: EventBody,
}

#[derive(Clone, Deserialize)]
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

#[derive(Clone, Deserialize)]
pub struct ReactionItem {
    #[serde(rename = "type")]
    pub kind: String,
    pub channel: Option<String>,
    pub ts: Option<String>,
}

#[derive(Clone, Deserialize)]
pub struct RevokedTokens {
    #[serde(default)]
    pub bot: Vec<String>,
}

#[derive(Clone, Deserialize)]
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
    pub app_token: Option<String>,
}

#[derive(Deserialize)]
pub struct OpenedConnection {
    pub url: String,
}

#[derive(Deserialize)]
pub struct TokenOwner {
    pub team_id: Option<String>,
    pub user_id: Option<String>,
    pub bot_id: Option<String>,
    pub app_id: Option<String>,
}

#[derive(Deserialize)]
pub struct BotInfo {
    pub bot: Bot,
}

#[derive(Deserialize)]
pub struct Bot {
    pub app_id: String,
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
    pub id: String,
    team_id: Option<String>,
    is_bot: Option<bool>,
    deleted: Option<bool>,
    is_restricted: Option<bool>,
    is_ultra_restricted: Option<bool>,
    is_stranger: Option<bool>,
    is_email_confirmed: Option<bool>,
    enterprise_user: Option<EnterpriseMember>,
    #[serde(default)]
    profile: MemberProfile,
}

impl Member {
    pub fn confirmed_email(&self, team_id: &str) -> Option<String> {
        let barred =
            [self.is_bot, self.deleted, self.is_restricted, self.is_ultra_restricted, self.is_stranger];
        let full = !barred.contains(&Some(true)) && self.is_email_confirmed != Some(false);

        self.profile.email.clone().filter(|_| full && self.belongs_to(team_id))
    }

    fn belongs_to(&self, team_id: &str) -> bool {
        let shared = self.enterprise_user.as_ref().and_then(|member| member.teams.as_ref());

        self.team_id.as_ref().is_none_or(|home| home == team_id)
            || shared.is_some_and(|teams| teams.iter().any(|team| team == team_id))
    }
}

#[derive(Deserialize)]
pub struct EnterpriseMember {
    teams: Option<Vec<String>>,
}

#[derive(Default, Deserialize)]
pub struct MemberProfile {
    email: Option<String>,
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
pub struct ChannelInfo {
    pub channel: Channel,
}

#[derive(Clone, Deserialize)]
pub struct Channel {
    pub name: Option<String>,
    #[serde(default)]
    pub is_channel: bool,
    #[serde(default = "unknown_is_private")]
    pub is_private: bool,
    #[serde(default)]
    pub is_archived: bool,
}

impl Channel {
    pub fn is_public(&self) -> bool {
        self.is_channel && !self.is_private
    }
}

fn unknown_is_private() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::Member;

    fn email(details: Value) -> Option<String> {
        let mut user = json!({ "id": "U1", "profile": { "email": "ada@example.org" } });
        user.as_object_mut().unwrap().extend(details.as_object().unwrap().clone());
        serde_json::from_value::<Member>(user).unwrap().confirmed_email("T1")
    }

    #[test]
    fn only_full_members_of_the_workspace_have_a_confirmed_email() {
        for member in [
            json!({}),
            json!({ "team_id": "T1", "is_restricted": false, "is_email_confirmed": true }),
            json!({ "team_id": "T1", "is_stranger": null, "enterprise_user": null }),
            json!({ "team_id": "E1", "enterprise_user": { "teams": ["T2", "T1"] } }),
        ] {
            assert_eq!(email(member.clone()).as_deref(), Some("ada@example.org"), "{member}");
        }

        for other in [
            json!({ "is_bot": true }),
            json!({ "deleted": true }),
            json!({ "is_restricted": true }),
            json!({ "is_restricted": true, "is_ultra_restricted": true }),
            json!({ "is_stranger": true }),
            json!({ "is_email_confirmed": false }),
            json!({ "team_id": "T2" }),
            json!({ "team_id": "T2", "enterprise_user": { "teams": ["T2"] } }),
        ] {
            assert_eq!(email(other.clone()), None, "{other}");
        }
    }
}
