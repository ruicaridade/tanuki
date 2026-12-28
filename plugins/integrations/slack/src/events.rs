use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use regex::Regex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tanuki_plugin::protocol::{PluginConversation, PluginEvent, PluginOccurrence};
use uuid::Uuid;

use crate::NAME;
use crate::avatar::BotAvatar;
use crate::channels::Target;
use crate::errors::Result;

const POSTED: &str = "Slack message posted.";
const DIRECT_CHANNEL: &str = "im";
const PUBLIC_CHANNEL: &str = "channel";
pub const PUBLIC_MEMORY_ACTOR: &str = "public";
const PRIVATE_MEMORY_PREFIX: &str = "private";
const MEMORY_ACTOR_LIMIT: usize = 100;

pub trait Event: Serialize + DeserializeOwned {
    const NAME: &'static str;

    fn event(&self) -> Result<PluginEvent> {
        Ok(PluginEvent {
            event_type: Self::NAME.to_owned(),
            data: serde_json::from_value(serde_json::to_value(self)?)?,
            ..PluginEvent::default()
        })
    }

    fn read(event: &PluginOccurrence) -> Option<Self> {
        let data = Value::Object(event.data.clone());
        (event.event_type == Self::NAME).then(|| serde_json::from_value(data).ok())?
    }
}

macro_rules! events {
    ($($event:ty => $name:literal),+ $(,)?) => {
        $(
            impl Event for $event {
                const NAME: &'static str = $name;
            }
        )+
    };
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub bot_id: Uuid,
    pub team_id: String,
    pub channel_id: String,
    pub thread_ts: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlackAttachment {
    pub file_id: String,
    pub name: String,
    pub mimetype: Option<String>,
    pub size: Option<u64>,
    pub url: Option<String>,
    pub path: Option<String>,
    pub skipped: Option<String>,
    #[serde(default)]
    pub lookup: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackMessageReceived {
    pub team_id: String,
    pub channel_id: String,
    pub channel_type: Option<String>,
    pub ts: String,
    pub thread_ts: Option<String>,
    pub user_id: Option<String>,
    pub author_is_bot: bool,
    pub posted_by_bot_id: Option<Uuid>,
    pub direct_to_user_id: Option<String>,
    pub mentioned_user_ids: Vec<String>,
    pub is_thread_reply: bool,
    pub text: String,
    #[serde(default)]
    pub files: Vec<SlackAttachment>,
}

impl SlackMessageReceived {
    pub fn is_direct(&self) -> bool {
        self.channel_type.as_deref() == Some(DIRECT_CHANNEL)
    }

    pub fn addresses(&self, bot_user_id: Option<&str>) -> bool {
        let mentioned = self.mentioned_user_ids.iter().any(|user_id| Some(&**user_id) == bot_user_id);
        !self.author_is_bot && (self.is_direct() || mentioned)
    }

    pub fn thread_root(&self) -> Option<&str> {
        self.thread_ts.as_deref().or_else(|| (!self.is_direct()).then_some(&*self.ts))
    }

    pub fn place(&self, bot_id: Uuid) -> Place {
        Place {
            bot_id,
            team_id: self.team_id.clone(),
            channel_id: self.channel_id.clone(),
            thread_ts: self.thread_root().map(str::to_owned),
        }
    }

    pub fn aside(&self, bot_id: Uuid) -> Place {
        Place { thread_ts: self.thread_ts.clone().filter(|_| self.is_thread_reply), ..self.place(bot_id) }
    }
}

impl SlackMessageReceived {
    pub fn conversation(&self) -> PluginConversation {
        PluginConversation {
            key: self.conversation_key(),
            actor_id: actor(&self.team_id, self.user_id.as_deref().unwrap_or("unknown")),
            memory_actor_id: self.memory_actor_id(),
            author_bot_id: self.posted_by_bot_id,
            starts_turn: true,
            target: (!self.is_direct()).then(|| Target::answering(self).to_string()),
        }
    }

    pub fn conversation_key(&self) -> String {
        let place = match self.thread_root() {
            Some(root) => root.to_owned(),
            None => moment(&self.ts).unwrap_or_default().date_naive().to_string(),
        };
        format!("{}{place}", channel_prefix(&self.team_id, &self.channel_id))
    }

    fn memory_actor_id(&self) -> String {
        if self.channel_type.as_deref() == Some(PUBLIC_CHANNEL) {
            return PUBLIC_MEMORY_ACTOR.to_owned();
        }

        channel_actor(&self.team_id, &self.channel_id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackChannelRestricted {
    pub team_id: String,
    pub channel_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackReactionChanged {
    pub bot_id: Uuid,
    pub request_id: Uuid,
    pub actor_id: String,
    pub emoji: String,
    pub added: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackMessagePosted {
    #[serde(flatten)]
    pub place: Place,
    pub ts: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackMessageRequested {
    #[serde(flatten)]
    pub place: Place,
    pub text: String,
    #[serde(default)]
    pub initiator_user_id: Option<Uuid>,
    #[serde(default)]
    pub visible_to: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackMessageFailed {
    #[serde(flatten)]
    pub place: Place,
    pub uncertain: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackFileShared {
    #[serde(flatten)]
    pub place: Place,
    pub file_id: String,
    pub name: String,
    pub size: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlackReply {
    #[serde(flatten)]
    pub place: Place,
    pub initiator_user_id: Option<Uuid>,
    #[serde(default)]
    pub visible_to: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAppRequested {
    pub bot_id: Uuid,
    pub team_id: String,
    pub slack_app_id: Uuid,
    pub reply: Option<SlackReply>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAppCreated {
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAppFailed {
    pub bot_id: Uuid,
    pub team_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAppSwitchRequested {
    pub bot_id: Uuid,
    pub team_id: String,
    pub slack_app_id: Uuid,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAppDisconnected {
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackDisconnectionNoticeRequested {
    pub bot_id: Uuid,
    pub team_id: String,
    pub user_id: String,
    pub app_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAppInstalled {
    pub bot_id: Uuid,
    pub team_id: String,
    pub bot_user_id: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlackUninstallReason {
    AppUninstalled,
    TokensRevoked,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAppUninstalled {
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: String,
    pub reason: SlackUninstallReason,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAppDeleted {
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAppDeletionRequested {
    pub bot_id: Uuid,
    pub team_id: String,
    pub slack_app_id: Uuid,
    #[serde(default)]
    pub repeats: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAppForgotten {
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: Option<String>,
    pub forgotten_by: Uuid,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAppDeletionFailed {
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackAvatarPreviewRequested {
    #[serde(flatten)]
    pub place: Place,
    pub title: String,
    pub avatar: BotAvatar,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackWorkspaceConnected {
    pub team_id: String,
    pub user_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackWorkspaceRemovalRequested {
    pub team_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackWorkspaceRemoved {
    pub team_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlackTypingExpired {
    #[serde(flatten)]
    pub place: Place,
    pub request_id: Uuid,
    pub refreshes: u32,
}

events!(
    SlackMessageReceived => "slack.message.received",
    SlackChannelRestricted => "slack.channel.restricted",
    SlackReactionChanged => "slack.reaction.changed",
    SlackMessagePosted => "slack.message.posted",
    SlackMessageRequested => "slack.message.requested",
    SlackMessageFailed => "slack.message.failed",
    SlackFileShared => "slack.file.shared",
    SlackAppRequested => "slack.app.requested",
    SlackAppCreated => "slack.app.created",
    SlackAppFailed => "slack.app.failed",
    SlackAppSwitchRequested => "slack.app_switch.requested",
    SlackAppDisconnected => "slack.app.disconnected",
    SlackDisconnectionNoticeRequested => "slack.disconnection_notice.requested",
    SlackAppInstalled => "slack.app.installed",
    SlackAppUninstalled => "slack.app.uninstalled",
    SlackAppDeleted => "slack.app.deleted",
    SlackAppDeletionRequested => "slack.app_deletion.requested",
    SlackAppForgotten => "slack.app.forgotten",
    SlackAppDeletionFailed => "slack.app_deletion.failed",
    SlackAvatarPreviewRequested => "slack.avatar_preview.requested",
    SlackWorkspaceConnected => "slack.workspace.connected",
    SlackWorkspaceRemovalRequested => "slack.workspace_removal.requested",
    SlackWorkspaceRemoved => "slack.workspace.removed",
    SlackTypingExpired => "slack.typing.expired",
);

impl SlackMessagePosted {
    pub fn receipt(&self) -> Result<PluginEvent> {
        let Place { team_id, channel_id, thread_ts, .. } = &self.place;
        let data =
            json!({ "team_id": team_id, "channel_id": channel_id, "ts": self.ts, "thread_ts": thread_ts });

        Ok(PluginEvent {
            key: Some(message_key(Self::NAME, team_id, channel_id, &self.ts)),
            result: Some(json!({ "text": POSTED, "data": data })),
            ..self.event()?
        })
    }
}

pub fn message_key(event_type: &str, team_id: &str, channel_id: &str, ts: &str) -> String {
    format!("{event_type}:{team_id}:{channel_id}:{ts}")
}

pub fn channel_prefix(team_id: &str, channel_id: &str) -> String {
    format!("{NAME}:{team_id}:{channel_id}:")
}

pub fn channel_actor(team_id: &str, channel_id: &str) -> String {
    let actor = format!("{PRIVATE_MEMORY_PREFIX}-{NAME}-{team_id}-{channel_id}");

    if actor.chars().count() <= MEMORY_ACTOR_LIMIT {
        return actor;
    }

    format!("{PRIVATE_MEMORY_PREFIX}-{}", hex::encode(Sha256::digest(actor)))
}

pub fn actor(team_id: &str, user_id: &str) -> String {
    format!("{NAME}-{team_id}-{user_id}")
}

pub fn mentioned_users(text: &str) -> Vec<String> {
    static MENTION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"<@([UW][A-Z0-9]+)(?:\|[^>]*)?>").expect("a valid pattern"));

    let mut found: Vec<String> = Vec::new();

    for (_, [user]) in MENTION.captures_iter(text).map(|mention| mention.extract()) {
        if !found.iter().any(|known| known == user) {
            found.push(user.to_owned());
        }
    }

    found
}

pub fn moment(ts: &str) -> Option<DateTime<Utc>> {
    let seconds: f64 = ts.parse().ok()?;
    DateTime::from_timestamp_micros((seconds * 1_000_000.0).round() as i64)
}
