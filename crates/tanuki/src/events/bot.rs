use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::event::{Draft, Event, On, event};
use crate::events::{BotEvent, TurnEvent};
use crate::protocol::TurnUsage;
use crate::schema::access::BotAccessLevel;
use crate::schema::avatar::BotAvatar;
use crate::schema::conversation::Conversation;
use crate::schema::schema;
use crate::schema::turn::TurnReply;
use crate::stored_by_name;

#[schema]
#[derive(Default)]
pub enum TurnDelivery {
    #[default]
    Origin,
    None,
}

stored_by_name!(TurnDelivery);

#[schema]
pub enum TurnSkipReason {
    HopLimit,
    BotMissing,
    AccessDenied,
    Answered,
    TooManyWaiting,
    Stopped,
}

#[schema]
pub enum ToolOutcome {
    Completed,
    Failed,
    Refused,
}

#[event("bot.created", is(BotEvent), trigger_fields(name), activity)]
pub struct BotCreated {
    pub bot_id: Uuid,
    pub name: String,
}

#[event("bot.updated", is(BotEvent), trigger_fields(name), activity)]
pub struct BotUpdated {
    pub bot_id: Uuid,
    pub name: String,
}

#[event("bot.status.changed", is(BotEvent), starts_workflows = false)]
pub struct BotStatusChanged {
    pub bot_id: Uuid,
}

#[event("bot.avatar.changed", is(BotEvent), trigger_fields(name), activity, upgrade = upgrade_avatar)]
pub struct BotAvatarChanged {
    pub bot_id: Uuid,
    pub name: String,
    pub avatar: BotAvatar,
}

fn upgrade_avatar(mut payload: crate::schema::JsonObject) -> crate::schema::JsonObject {
    if let Some(avatar) = payload.get_mut("avatar") {
        *avatar = BotAvatar::upgrade(avatar.take());
    }

    payload
}

#[event("bot.deleted", is(BotEvent), trigger_fields(name))]
pub struct BotDeleted {
    pub bot_id: Uuid,
    pub name: String,
}

#[event("bot.access.granted", is(BotEvent), trigger_fields(level, previous_level), activity)]
pub struct BotAccessGranted {
    pub bot_id: Uuid,
    pub user_id: Uuid,
    pub email: String,
    pub level: BotAccessLevel,
    pub previous_level: Option<BotAccessLevel>,
    pub granted_by: Option<Uuid>,
}

#[event("bot.access.revoked", is(BotEvent), trigger_fields(level), activity)]
pub struct BotAccessRevoked {
    pub bot_id: Uuid,
    pub user_id: Uuid,
    pub email: String,
    pub level: BotAccessLevel,
    pub revoked_by: Option<Uuid>,
}

#[event("bot.access.changed", is(BotEvent), trigger_fields(open_to_everyone), activity)]
pub struct BotAccessChanged {
    pub bot_id: Uuid,
    pub open_to_everyone: bool,
    pub changed_by: Option<Uuid>,
}

#[event("bot.subscription.created", is(BotEvent), trigger_fields(event_type), activity)]
pub struct BotSubscriptionCreated {
    pub bot_id: Uuid,
    pub subscription_id: Uuid,
    pub event_type: String,
    pub created_by: String,
    pub created_by_user_id: Option<Uuid>,
}

#[event("bot.subscription.deleted", is(BotEvent), trigger_fields(event_type), activity)]
pub struct BotSubscriptionDeleted {
    pub bot_id: Uuid,
    pub subscription_id: Uuid,
    pub event_type: String,
    pub deleted_by: String,
    pub deleted_by_user_id: Option<Uuid>,
}

#[event("bot.connection.assigned", is(BotEvent), trigger_fields(plugin), activity)]
pub struct BotConnectionAssigned {
    pub bot_id: Uuid,
    pub plugin: String,
    pub connection_id: Uuid,
    pub connection_name: String,
    pub previous_connection_id: Option<Uuid>,
    pub assigned_by: Option<Uuid>,
}

#[event("bot.connection.unassigned", is(BotEvent), trigger_fields(plugin), activity)]
pub struct BotConnectionUnassigned {
    pub bot_id: Uuid,
    pub plugin: String,
    pub connection_id: Uuid,
    pub connection_name: String,
    pub unassigned_by: Option<Uuid>,
}

#[event("bot.skill.updated", is(BotEvent), trigger_fields(skill, replaced), activity)]
pub struct BotSkillUpdated {
    pub bot_id: Uuid,
    pub skill: String,
    pub paths: Vec<String>,
    pub replaced: bool,
    pub updated_by: Option<Uuid>,
}

#[event("bot.skill.deleted", is(BotEvent), trigger_fields(skill), activity)]
pub struct BotSkillDeleted {
    pub bot_id: Uuid,
    pub skill: String,
    pub deleted_by: Option<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Turn {
    pub bot_id: Uuid,
    pub origin_event_id: Uuid,
    pub origin_plugin: Option<String>,
    pub conversation_key: String,
    pub delivery: TurnDelivery,
    #[serde(default)]
    pub initiator_user_id: Option<Uuid>,
    #[serde(default)]
    pub task_id: Option<Uuid>,
    #[serde(default)]
    pub team_id: Option<Uuid>,
}

impl Turn {
    pub fn answered_by(&self, plugin: &str) -> bool {
        self.origin_plugin.as_deref() == Some(plugin) && self.delivery == TurnDelivery::Origin
    }

    pub fn spoken_by(&self, user_id: Option<Uuid>) -> Self {
        Self { initiator_user_id: user_id, ..self.clone() }
    }
}

macro_rules! turn_events {
    ($($event:ty),+ $(,)?) => {
        $(
            impl BotEvent for $event {
                fn bot_id(&self) -> Uuid {
                    self.turn.bot_id
                }
            }

            impl TurnEvent for $event {
                fn turn(&self) -> &Turn {
                    &self.turn
                }
            }
        )+
    };
}

turn_events!(BotTurnRequested, BotTurnCompleted, BotTurnSkipped, BotTurnFailed, BotReplyFailed);

#[event(
    "bot.turn.requested",
    is(BotEvent, TurnEvent),
    trigger_fields(origin_plugin, delivery),
    activity,
    upgrade = drop_concurrency
)]
pub struct BotTurnRequested {
    #[serde(flatten)]
    pub turn: Turn,
    #[serde(default)]
    pub background: bool,
    #[serde(default)]
    pub isolated: bool,
    pub subscription_id: Option<Uuid>,
    pub actor_id: String,
    pub memory_actor_id: String,
    pub instruction: Option<String>,
    #[serde(default)]
    pub finished_batch_id: Option<Uuid>,
    #[serde(default)]
    pub team_message_id: Option<Uuid>,
}

fn drop_concurrency(mut payload: crate::schema::JsonObject) -> crate::schema::JsonObject {
    payload.remove("max_concurrency");
    payload
}

impl BotTurnRequested {
    pub fn partition(&self) -> String {
        if self.isolated {
            return format!("isolated:{}", self.turn.bot_id);
        }

        format!("{}:{}", self.turn.bot_id, self.turn.conversation_key)
    }

    pub fn answers_in_thread(&self) -> bool {
        self.team_message_id.is_some() && self.turn.delivery == TurnDelivery::None
    }

    pub fn continues(&self, running: &Self) -> bool {
        self.memory_actor_id == running.memory_actor_id
            && self.turn.origin_plugin == running.turn.origin_plugin
            && self.turn.delivery == running.turn.delivery
            && self.instruction == running.instruction
    }
}

impl On<BotTurnRequested> {
    pub fn completed(&self, reply: TurnReply, speaker: Option<Uuid>, hops: u32) -> Draft<BotTurnCompleted> {
        BotTurnCompleted {
            turn: self.turn.spoken_by(speaker),
            text: reply.text,
            silent: reply.silent,
            delivered: reply.delivered,
            notice: reply.notice,
            usage: Some(reply.usage),
        }
        .keyed(format!("{}:{}", BotTurnCompleted::NAME, self.id()))
        .caused_by(self.envelope())
        .hops(hops)
    }

    pub fn skipped(&self, reason: TurnSkipReason) -> BotTurnSkipped {
        BotTurnSkipped {
            turn: self.turn.clone(),
            reason,
            subscription_id: None,
            answered_by: None,
            owner_emails: Vec::new(),
        }
    }

    pub fn failed(
        &self,
        reason: impl Into<String>,
        speaker: Option<Uuid>,
        usage: Option<TurnUsage>,
    ) -> Draft<BotTurnFailed> {
        BotTurnFailed { turn: self.turn.spoken_by(speaker), usage, reason: reason.into() }
            .keyed(format!("{}:{}", BotTurnFailed::NAME, self.id()))
            .caused_by(self.envelope())
    }
}

#[event(
    "bot.turn.completed",
    is(BotEvent, TurnEvent),
    trigger_fields(origin_plugin, delivery, silent),
    activity
)]
pub struct BotTurnCompleted {
    #[serde(flatten)]
    pub turn: Turn,
    pub text: String,
    pub silent: bool,
    #[serde(default)]
    pub delivered: bool,
    #[serde(default)]
    pub notice: Option<String>,
    #[serde(default)]
    pub usage: Option<TurnUsage>,
}

#[schema]
pub struct MessageFile {
    pub id: Uuid,
    pub name: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MessageDestination {
    Conversation(Turn),
    Channel { plugin: String, target: String },
}

impl MessageDestination {
    pub fn answers(&self, plugin: &str) -> bool {
        matches!(self, Self::Conversation(turn) if turn.answered_by(plugin))
    }

    pub fn is_channel_of(&self, name: &str) -> bool {
        matches!(self, Self::Channel { plugin, .. } if plugin == name)
    }

    pub fn partition(&self, bot_id: Uuid) -> String {
        match self {
            Self::Conversation(turn) => format!("message:{bot_id}:{}", turn.conversation_key),
            Self::Channel { plugin, target } => format!("message:{bot_id}:{plugin}:{target}"),
        }
    }
}

#[event("bot.message.requested", is(BotEvent), starts_workflows = false)]
pub struct BotMessageRequested {
    pub bot_id: Uuid,
    pub destination: MessageDestination,
    pub text: String,
    #[serde(default)]
    pub files: Vec<MessageFile>,
    #[serde(default)]
    pub speaker_user_id: Option<Uuid>,
    #[serde(default)]
    pub ends_turn: bool,
}

impl BotMessageRequested {
    pub fn answered(&self) -> Option<&Turn> {
        match &self.destination {
            MessageDestination::Conversation(turn) => Some(turn),
            MessageDestination::Channel { .. } => None,
        }
    }
}

#[event("bot.message.declined", is(BotEvent), starts_workflows = false)]
pub struct BotMessageDeclined {
    pub bot_id: Uuid,
}

#[event("bot.message.failed", is(BotEvent), trigger_fields(plugin, uncertain), activity)]
pub struct BotMessageFailed {
    pub bot_id: Uuid,
    pub message_id: Uuid,
    pub plugin: String,
    pub target: String,
    pub uncertain: bool,
}

#[event(
    "bot.turn.skipped",
    is(BotEvent, TurnEvent),
    trigger_fields(origin_plugin, delivery, reason),
    activity
)]
pub struct BotTurnSkipped {
    #[serde(flatten)]
    pub turn: Turn,
    pub reason: TurnSkipReason,
    #[serde(default)]
    pub subscription_id: Option<Uuid>,
    #[serde(default)]
    pub answered_by: Option<Uuid>,
    #[serde(default)]
    pub owner_emails: Vec<String>,
}

#[event("bot.turn.failed", is(BotEvent, TurnEvent), trigger_fields(origin_plugin, delivery), activity)]
pub struct BotTurnFailed {
    #[serde(flatten)]
    pub turn: Turn,
    #[serde(default)]
    pub usage: Option<TurnUsage>,
    pub reason: String,
}

#[event("bot.reply.failed", is(BotEvent, TurnEvent), trigger_fields(origin_plugin, uncertain), activity)]
pub struct BotReplyFailed {
    #[serde(flatten)]
    pub turn: Turn,
    #[serde(default)]
    pub message_id: Option<Uuid>,
    pub uncertain: bool,
}

#[event("bot.task.requested", is(BotEvent), starts_workflows = false)]
pub struct BotTaskRequested {
    pub bot_id: Uuid,
    pub task_id: Uuid,
    pub text: String,
}

#[event("bot.tool.called", is(BotEvent), starts_workflows = false)]
pub struct BotToolCalled {
    pub bot_id: Uuid,
    pub plugin: Option<String>,
    pub tool: String,
    pub external_write: bool,
    pub outcome: ToolOutcome,
    #[serde(default)]
    pub operation_id: Option<Uuid>,
}

#[event("bot.turn.resumed", is(BotEvent), starts_workflows = false)]
pub struct BotTurnResumed {
    pub bot_id: Uuid,
}

#[event("bot.reply.posted", is(BotEvent), starts_workflows = false)]
pub struct BotReplyPosted {
    pub bot_id: Uuid,
    pub plugin: String,
}

#[event("bot.notice.requested", is(BotEvent), starts_workflows = false)]
pub struct BotNoticeRequested {
    pub bot_id: Uuid,
    pub conversation: Conversation,
    pub text: String,
    #[serde(default)]
    pub repeats: usize,
}

#[event("bot.notice.posted", is(BotEvent), starts_workflows = false)]
pub struct BotNoticePosted {
    pub bot_id: Uuid,
    pub plugin: String,
}

#[event("bot.notice.failed", is(BotEvent), activity)]
pub struct BotNoticeFailed {
    pub bot_id: Uuid,
    pub text: String,
}

pub const TURN_OUTCOMES: [&str; 3] = [BotTurnCompleted::NAME, BotTurnSkipped::NAME, BotTurnFailed::NAME];

#[derive(Clone)]
pub enum TurnOutcome {
    Completed(On<BotTurnCompleted>),
    Skipped(On<BotTurnSkipped>),
    Failed(On<BotTurnFailed>),
}

impl TurnOutcome {
    pub fn read(event: &crate::event::Occurrence) -> Option<Self> {
        event
            .on()
            .map(Self::Completed)
            .or_else(|| event.on().map(Self::Skipped))
            .or_else(|| event.on().map(Self::Failed))
    }
}
