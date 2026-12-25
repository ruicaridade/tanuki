use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tanuki::memory::{PUBLIC_MEMORY_ACTOR, private_memory_actor};
use tanuki::prelude::*;
use tanuki::schema::avatar::BotAvatar;
use tanuki::schema::workflow::WorkflowResult;

use crate::NAME;

const DIRECT_CHANNEL: &str = "im";
const PUBLIC_CHANNEL: &str = "channel";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Place {
    pub bot_id: Uuid,
    pub team_id: String,
    pub channel_id: String,
    pub thread_ts: Option<String>,
}

macro_rules! happens_in_a_place {
    ($($event:ty),+ $(,)?) => {
        $(
            impl BotEvent for $event {
                fn bot_id(&self) -> Uuid {
                    self.place.bot_id
                }
            }
        )+
    };
}

happens_in_a_place!(
    SlackMessagePosted,
    SlackMessageRequested,
    SlackMessageFailed,
    SlackFileShared,
    SlackAvatarPreviewRequested,
    SlackTypingExpired,
);

#[schema]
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

#[event("slack.message.received", is(Conversational), store_unmatched = false)]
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

impl Conversational for SlackMessageReceived {
    fn conversation_key(&self) -> String {
        let place = match self.thread_root() {
            Some(root) => root.to_owned(),
            None => moment(&self.ts).unwrap_or_default().date_naive().to_string(),
        };
        format!("{}{place}", channel_prefix(&self.team_id, &self.channel_id))
    }

    fn actor_id(&self) -> String {
        actor(&self.team_id, self.user_id.as_deref().unwrap_or("unknown"))
    }

    fn memory_actor_id(&self) -> String {
        if self.channel_type.as_deref() == Some(PUBLIC_CHANNEL) {
            return PUBLIC_MEMORY_ACTOR.to_owned();
        }

        channel_actor(&self.team_id, &self.channel_id)
    }

    fn author_bot_id(&self) -> Option<Uuid> {
        self.posted_by_bot_id
    }
}

#[event("slack.channel.restricted", is(VisibilityNarrowed))]
pub struct SlackChannelRestricted {
    pub team_id: String,
    pub channel_id: String,
}

impl VisibilityNarrowed for SlackChannelRestricted {
    fn conversation_prefix(&self) -> String {
        channel_prefix(&self.team_id, &self.channel_id)
    }

    fn memory_actor_id(&self) -> String {
        channel_actor(&self.team_id, &self.channel_id)
    }
}

#[event("slack.reaction.changed", is(BotEvent, ReplyReaction), store_unmatched = false)]
pub struct SlackReactionChanged {
    pub bot_id: Uuid,
    pub request_id: Uuid,
    pub actor_id: String,
    pub emoji: String,
    pub added: bool,
}

impl ReplyReaction for SlackReactionChanged {
    fn request_id(&self) -> Uuid {
        self.request_id
    }

    fn actor_id(&self) -> &str {
        &self.actor_id
    }

    fn emoji(&self) -> &str {
        &self.emoji
    }

    fn added(&self) -> bool {
        self.added
    }
}

#[event("slack.message.posted", is(WorkflowReceipt))]
pub struct SlackMessagePosted {
    #[serde(flatten)]
    pub place: Place,
    pub ts: String,
}

impl WorkflowReceipt for SlackMessagePosted {
    fn workflow_result(&self) -> Result<WorkflowResult> {
        WorkflowResult::text("Slack message posted.")
            .with("team_id", &self.place.team_id)?
            .with("channel_id", &self.place.channel_id)?
            .with("ts", &self.ts)?
            .with("thread_ts", &self.place.thread_ts)
    }
}

#[event("slack.message.requested", is(BotEvent))]
pub struct SlackMessageRequested {
    #[serde(flatten)]
    pub place: Place,
    pub text: String,
    #[serde(default)]
    pub initiator_user_id: Option<Uuid>,
    #[serde(default)]
    pub visible_to: Option<String>,
}

#[event("slack.message.failed", is(BotEvent), trigger_fields(team_id, channel_id, uncertain), activity)]
pub struct SlackMessageFailed {
    #[serde(flatten)]
    pub place: Place,
    pub uncertain: bool,
}

#[event("slack.file.shared", is(BotEvent))]
pub struct SlackFileShared {
    #[serde(flatten)]
    pub place: Place,
    pub file_id: String,
    pub name: String,
    pub size: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SlackReply {
    #[serde(flatten)]
    pub place: Place,
    pub initiator_user_id: Option<Uuid>,
    #[serde(default)]
    pub visible_to: Option<String>,
}

#[event("slack.app.requested", is(BotEvent))]
pub struct SlackAppRequested {
    pub bot_id: Uuid,
    pub team_id: String,
    pub slack_app_id: Uuid,
    pub reply: Option<SlackReply>,
}

#[event("slack.app.created", is(BotEvent))]
pub struct SlackAppCreated {
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: String,
}

#[event("slack.app.failed", is(BotEvent))]
pub struct SlackAppFailed {
    pub bot_id: Uuid,
    pub team_id: String,
    pub reason: String,
}

#[event("slack.app.installed", is(BotEvent))]
pub struct SlackAppInstalled {
    pub bot_id: Uuid,
    pub team_id: String,
    pub bot_user_id: String,
}

#[schema]
pub enum SlackUninstallReason {
    AppUninstalled,
    TokensRevoked,
}

#[event("slack.app.uninstalled", is(BotEvent))]
pub struct SlackAppUninstalled {
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: String,
    pub reason: SlackUninstallReason,
}

#[event("slack.app.deleted", is(BotEvent))]
pub struct SlackAppDeleted {
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: Option<String>,
}

#[event("slack.app_deletion.requested", is(BotEvent))]
pub struct SlackAppDeletionRequested {
    pub bot_id: Uuid,
    pub team_id: String,
    pub slack_app_id: Uuid,
    #[serde(default)]
    pub repeats: usize,
}

#[event("slack.app.forgotten", is(BotEvent))]
pub struct SlackAppForgotten {
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: Option<String>,
    pub forgotten_by: Uuid,
}

#[event("slack.app_deletion.failed", is(BotEvent), activity)]
pub struct SlackAppDeletionFailed {
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: String,
    pub reason: String,
}

#[event("slack.avatar_preview.requested", is(BotEvent))]
pub struct SlackAvatarPreviewRequested {
    #[serde(flatten)]
    pub place: Place,
    pub title: String,
    pub avatar: BotAvatar,
}

#[event("slack.workspace.connected")]
pub struct SlackWorkspaceConnected {
    pub team_id: String,
    pub user_id: String,
}

#[event("slack.workspace_removal.requested")]
pub struct SlackWorkspaceRemovalRequested {
    pub team_id: String,
}

#[event("slack.workspace.removed")]
pub struct SlackWorkspaceRemoved {
    pub team_id: String,
}

#[event("slack.typing.expired", is(BotEvent))]
pub struct SlackTypingExpired {
    #[serde(flatten)]
    pub place: Place,
    pub request_id: Uuid,
    pub refreshes: u32,
}

pub fn message_key(event_type: &str, team_id: &str, channel_id: &str, ts: &str) -> String {
    format!("{event_type}:{team_id}:{channel_id}:{ts}")
}

pub fn channel_prefix(team_id: &str, channel_id: &str) -> String {
    format!("{NAME}:{team_id}:{channel_id}:")
}

pub fn channel_actor(team_id: &str, channel_id: &str) -> String {
    private_memory_actor(&[NAME, team_id, channel_id])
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
