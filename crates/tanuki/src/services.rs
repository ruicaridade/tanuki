use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use axum::http::{HeaderValue, Method, StatusCode};
use bytes::Bytes;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::error::{Failure, Result};
use crate::event::{Occurrence, On};
use crate::events::{BotTurnCompleted, MessageFile, TurnOutcome, VisibilityNarrowed};
use crate::hooks::Schedule;
use crate::models::{Bot, Subscription, TeamTask, User};
use crate::plugin::{ModelCatalog, ModelOffer};
use crate::protocol::{ComputerReadiness, TurnActivity};
use crate::schema::JsonObject;
use crate::schema::access::{BotAccessLevel, BotGrantListItem};
use crate::schema::bot::{BotCreate, BotMessageCreate, BotMessageDetail, BotPatch, BotProfilePatch};
use crate::schema::connection::{
    BotConnectionDetail, BotConnectionUpdate, BotConnectionVersion, ConnectionCreate, ConnectionDetail,
    ConnectionListItem, ConnectionPatch, ConnectionTypeListItem, UnsealedConnection,
};
use crate::schema::control::{ApprovalDetail, WaitingApproval};
use crate::schema::conversation::Conversation;
use crate::schema::identity::{UserDetail, VerifiedIdentity};
use crate::schema::permission::ToolPermission;
use crate::schema::subscription::{SubscriptionCreate, SubscriptionOrigin};
use crate::turn::ToolRequirements;

#[async_trait]
pub trait Identities: Send + Sync {
    async fn resolve(&self, identity: &VerifiedIdentity) -> Result<User>;

    async fn ensure_user(&self, email: &str) -> Result<User>;

    fn is_admin(&self, user: &User) -> bool;

    fn detail(&self, user: &User) -> UserDetail {
        UserDetail { id: user.id, email: user.email.clone(), admin: self.is_admin(user) }
    }
}

#[async_trait]
pub trait Access: Send + Sync {
    async fn level(&self, bot: &Bot, user_id: Option<Uuid>) -> Result<Option<BotAccessLevel>>;

    async fn allows(&self, bot: &Bot, user_id: Option<Uuid>, level: BotAccessLevel) -> Result<bool>;

    async fn require(&self, bot: &Bot, user_id: Option<Uuid>, level: BotAccessLevel) -> Result;

    async fn owner_emails(&self, bot: &Bot) -> Result<Vec<String>>;

    async fn levels(&self, bots: &[Bot], user_id: Option<Uuid>) -> Result<HashMap<Uuid, BotAccessLevel>>;

    async fn accessible(&self, bots: Vec<Bot>, user_id: Option<Uuid>) -> Result<Vec<Bot>>;

    async fn list_grants(&self, bot: &Bot) -> Result<Vec<BotGrantListItem>>;

    async fn grant(&self, bot: &Bot, email: &str, level: BotAccessLevel, granted_by: Option<Uuid>) -> Result;

    async fn grant_owner(&self, bot: &Bot, user_id: Uuid) -> Result;

    async fn revoke(&self, bot: &Bot, email: &str, revoked_by: Option<Uuid>) -> Result;

    async fn open(&self, bot: &Bot, to_everyone: bool, changed_by: Option<Uuid>) -> Result<Bot>;
}

#[async_trait]
pub trait Bots: Send + Sync {
    async fn list(&self) -> Result<Vec<Bot>>;

    async fn get(&self, name: &str) -> Result<Bot>;

    async fn find(&self, bot_id: Uuid) -> Result<Option<Bot>>;

    async fn create(&self, draft: BotCreate, owner_id: Uuid) -> Result<Bot>;

    async fn update(&self, bot: &Bot, changes: BotPatch, updated_by: Option<Uuid>) -> Result<Bot>;

    async fn update_profile(
        &self,
        bot: &Bot,
        profile: BotProfilePatch,
        updated_by: Option<Uuid>,
    ) -> Result<Bot>;

    async fn delete(&self, bot: &Bot) -> Result;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Author {
    pub name: String,
    pub user_id: Option<Uuid>,
    pub origin: SubscriptionOrigin,
}

impl Author {
    pub fn user(user: &User) -> Self {
        Self { name: user.actor_id(), user_id: Some(user.id), origin: SubscriptionOrigin::User }
    }

    pub fn system(name: impl Into<String>) -> Self {
        Self { name: name.into(), user_id: None, origin: SubscriptionOrigin::System }
    }
}

#[async_trait]
pub trait Models: Send + Sync {
    async fn catalog(&self) -> Result<ModelCatalog>;

    async fn offer(&self, offer: ModelOffer) -> Result;
}

#[async_trait]
pub trait Subscriptions: Send + Sync {
    async fn create_managed(
        &self,
        bot: &Bot,
        draft: SubscriptionCreate,
        author: &Author,
    ) -> Result<Subscription>;

    async fn subscribe(&self, bot: &Bot, draft: SubscriptionCreate, author: &Author) -> Result<Subscription>;

    async fn ensure(&self, bot: &Bot, draft: SubscriptionCreate, author: &Author) -> Result;

    async fn list(&self, bot: &Bot) -> Result<Vec<Subscription>>;

    async fn unsubscribe(
        &self,
        bot: &Bot,
        subscription_id: Uuid,
        deleted_by: &str,
        deleted_by_user_id: Option<Uuid>,
    ) -> Result;

    async fn connected_plugins(&self, bot: &Bot) -> Result<HashSet<String>>;
}

#[async_trait]
pub trait ConnectionResolver: Send + Sync {
    async fn resolve_assignment(
        &self,
        plugin: &str,
        binding: &BotConnectionVersion,
    ) -> Result<UnsealedConnection>;

    async fn unsealed(&self, bot: &Bot) -> Result<HashMap<String, UnsealedConnection>>;
}

#[async_trait]
pub trait Connections: ConnectionResolver {
    async fn is_admin(&self, user_id: Option<Uuid>) -> Result<bool>;

    async fn require_admin(&self, user_id: Option<Uuid>) -> Result;

    fn list_types(&self) -> Vec<ConnectionTypeListItem>;

    async fn list(&self) -> Result<Vec<ConnectionListItem>>;

    async fn check(&self, plugin: &str, name: &str) -> Result;

    async fn read(&self, plugin: &str, name: &str) -> Result<ConnectionDetail>;

    async fn create(&self, draft: ConnectionCreate, created_by: Option<Uuid>) -> Result<ConnectionDetail>;

    async fn update(
        &self,
        plugin: &str,
        name: &str,
        changes: ConnectionPatch,
        updated_by: Option<Uuid>,
    ) -> Result<ConnectionDetail>;

    async fn delete(&self, plugin: &str, name: &str, deleted_by: Option<Uuid>) -> Result;

    async fn list_for_bot(&self, bot: &Bot) -> Result<Vec<BotConnectionDetail>>;

    async fn assign(
        &self,
        bot: &Bot,
        plugin: &str,
        request: BotConnectionUpdate,
        assigned_by: Option<Uuid>,
    ) -> Result<BotConnectionDetail>;

    async fn connect(
        &self,
        bot: &Bot,
        plugin: &str,
        request: BotConnectionUpdate,
        assigned_by: Option<Uuid>,
    ) -> Result<BotConnectionDetail>;

    async fn unassign(&self, bot: &Bot, plugin: &str, unassigned_by: Option<Uuid>) -> Result;
}

pub struct DeliveryCheck {
    pub bot_id: Uuid,
    pub plugin: String,
    pub binding: Option<BotConnectionVersion>,
    pub permission: ToolPermission,
    pub arguments: JsonObject,
    pub requirements: ToolRequirements,
}

#[async_trait]
pub trait Deliveries: Send + Sync {
    async fn require(&self, check: DeliveryCheck) -> Result<JsonObject>;
}

#[async_trait]
pub trait MessageFiles: Send + Sync {
    async fn read(&self, file: &MessageFile) -> Result<Bytes>;

    async fn delete(&self, files: &[MessageFile]) -> Result;
}

#[async_trait]
pub trait BotConversation: Send + Sync {
    async fn send_message(
        &self,
        bot: &Bot,
        message: BotMessageCreate,
        user: &User,
    ) -> Result<BotMessageDetail>;

    async fn send_shared_message(
        &self,
        bot: &Bot,
        message: BotMessageCreate,
        user: &User,
    ) -> Result<BotMessageDetail>;

    async fn read_message(&self, bot: &Bot, message_id: Uuid, user: &User) -> Result<BotMessageDetail>;

    async fn stop_message(&self, bot: &Bot, message_id: Uuid, user: &User) -> Result<BotMessageDetail>;
}

#[async_trait]
pub trait Approvals: Send + Sync {
    async fn list_pending(&self, bot: &Bot, user: &User) -> Result<Vec<ApprovalDetail>>;

    async fn list_waiting(&self, origin_event_id: Uuid, user: &User) -> Result<Vec<WaitingApproval>>;

    async fn decide(
        &self,
        bot: &Bot,
        user: &User,
        approval_id: Uuid,
        approved: bool,
    ) -> Result<ApprovalDetail>;
}

pub struct TurnReply {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub text: String,
}

#[async_trait]
pub trait TurnHistory: Send + Sync {
    async fn find_turn_outcome(&self, origin_event_id: Uuid) -> Result<Option<TurnOutcome>>;

    async fn read_progress(&self, origin_event_id: Uuid) -> Result<TurnActivity>;

    async fn list_replies(&self, origin_event_ids: &[Uuid]) -> Result<HashMap<Uuid, Vec<TurnReply>>>;

    async fn list_team_tasks(&self, origin_event_id: Uuid) -> Result<Vec<TeamTask>>;

    async fn find_last_turn(
        &self,
        bot_id: Uuid,
        conversation_key: &str,
    ) -> Result<Option<On<BotTurnCompleted>>>;
}

#[async_trait]
pub trait Visibility: Send + Sync {
    async fn narrow(&self, narrowed: &On<dyn VisibilityNarrowed>) -> Result;

    async fn settle_actor(&self, conversation_key: &str, memory_actor_id: &str) -> Result<String>;
}

pub struct JoinedTeam {
    pub id: Uuid,
    pub name: String,
    pub leads: bool,
}

#[async_trait]
pub trait Teams: Send + Sync {
    async fn list_joined(&self, bot: &Bot) -> Result<Vec<JoinedTeam>>;
}

#[async_trait]
pub trait Notices: Send + Sync {
    async fn find_home(&self, created: &Occurrence) -> Result<Option<Conversation>>;

    async fn tell_requester(&self, about: &Occurrence, text: &str, topic: &str) -> Result;

    async fn tell_home(&self, subscription_id: Uuid, about: &Occurrence, text: &str, topic: &str) -> Result;
}

#[async_trait]
pub trait Scheduler: Send + Sync {
    async fn reconcile(&self, schedules: &[Schedule], prefix: Option<&str>) -> Result;

    async fn remove(&self, name: &str) -> Result;
}

#[async_trait]
pub trait WorkspaceFiles: Send + Sync {
    async fn read(&self, path: &str, limit: usize) -> Result<Bytes>;

    async fn write(&self, path: &str, data: Bytes) -> Result;
}

#[derive(Clone, Debug)]
pub struct ComputerRequest {
    pub method: Method,
    pub path: String,
    pub body: Bytes,
}

#[derive(Clone, Debug)]
pub struct ComputerReply {
    pub status: StatusCode,
    pub job: Option<HeaderValue>,
    pub body: Bytes,
}

#[async_trait]
pub trait Computer: Send + Sync {
    async fn wake(&self) -> Result<ComputerReadiness>;

    async fn send(&self, request: ComputerRequest) -> Result<ComputerReply>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Command {
    pub arguments: Vec<String>,
    pub environment: Vec<(String, String)>,
    pub timeout: Option<std::time::Duration>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[async_trait]
pub trait Commands: Send + Sync {
    async fn run(&self, command: Command) -> Result<CommandOutput>;

    async fn close(&self) -> Result {
        Ok(())
    }
}

#[derive(Debug, thiserror::Error, Failure)]
pub enum WorkspaceError {
    #[error("{reason}")]
    #[failure(name = "WorkspaceError")]
    Failed { reason: String },
    #[error("{reason}")]
    #[failure(name = "WorkspaceUnavailableError")]
    Unavailable { reason: String },
    #[error("{message}")]
    #[failure(name = "WorkspaceTimeoutError")]
    Timeout { message: String, stdout: String, stderr: String },
    #[error("{path:?} in the workspace can't be used: {reason}")]
    #[failure(name = "WorkspaceFileError")]
    File { path: String, reason: String },
    #[error("the computer is asleep")]
    #[failure(status = SERVICE_UNAVAILABLE, name = "ComputerAsleepError")]
    Asleep,
    #[error("the computer stopped answering; this may or may not have happened")]
    #[failure(status = BAD_GATEWAY, name = "ComputerUnansweredError")]
    Unanswered,
    #[error("this bot has no workspace; give it file or shell tools first")]
    #[failure(name = "WorkspaceMissingError")]
    Missing,
}
