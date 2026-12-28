use chrono::{DateTime, Utc};
use sqlx::types::Json;
use tanuki_plugin::protocol::PluginEvent;
use uuid::Uuid;

use crate::errors::Result;
use crate::events::{Event, SlackAppDeletionRequested, SlackAppDisconnected};
use crate::schema::{
    SlackAppDetail, SlackAppStatus, SlackUndeletedAppListItem, SlackWorkspaceDetail, SlackWorkspaceListItem,
};

pub const MISSING_APP_TOKEN: &str = "The Slack app needs an app token.";

pub struct Workspace {
    pub id: Uuid,
    pub team_id: String,
    pub user_id: String,
    pub refresh_token_sealed: String,
    pub access_token_sealed: String,
    pub access_expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub removing: bool,
}

impl Workspace {
    pub fn detail(self) -> SlackWorkspaceDetail {
        SlackWorkspaceDetail {
            team_id: self.team_id,
            user_id: self.user_id,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }

    pub fn list_item(self, apps: Vec<App>) -> SlackWorkspaceListItem {
        let unreachable_apps = apps.iter().filter(|app| app.is_unreachable()).count();
        let undeleted = apps.into_iter().filter(App::awaits_deletion);

        SlackWorkspaceListItem {
            team_id: self.team_id,
            user_id: self.user_id,
            created_at: self.created_at,
            removing: self.removing,
            unreachable_apps,
            undeleted_apps: undeleted.map(App::undeleted).collect(),
        }
    }
}

pub struct WorkspaceTokens {
    pub team_id: String,
    pub user_id: String,
    pub refresh_token_sealed: String,
    pub access_token_sealed: String,
    pub access_expires_at: DateTime<Utc>,
}

pub struct App {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub workspace_id: Uuid,
    pub team_id: String,
    pub status: SlackAppStatus,
    pub failure_reason: Option<String>,
    pub app_id: Option<String>,
    pub app_token_sealed: Option<String>,
    pub socket_mode: bool,
    pub connected_at: Option<DateTime<Utc>>,
    pub connection_error: Option<String>,
    pub needs_person_since: Option<DateTime<Utc>>,
    pub manifest_digest: Option<String>,
    pub icon_digest: Option<String>,
    pub bot_token_sealed: Option<String>,
    pub bot_user_id: Option<String>,
    pub updated_at: DateTime<Utc>,
}

impl App {
    pub fn awaits_deletion(&self) -> bool {
        self.status == SlackAppStatus::AwaitingDeletion
    }

    pub fn manageable_id(&self) -> Option<&String> {
        self.app_id.as_ref().filter(|_| !self.awaits_deletion())
    }

    pub fn needs_app_token(&self) -> bool {
        self.manageable_id().is_some() && self.app_token_sealed.is_none()
    }

    pub fn is_unreachable(&self) -> bool {
        let unready = self.app_token_sealed.is_none() || !self.socket_mode;
        self.connection_error.is_some() || (self.status.usable() && unready)
    }

    pub fn needs_person(&self) -> bool {
        self.needs_person_since.is_some() && self.connected_at.is_none()
    }

    pub fn detail(self) -> SlackAppDetail {
        SlackAppDetail {
            needs_app_token: self.needs_app_token(),
            team_id: self.team_id,
            status: self.status,
            failure_reason: self.failure_reason,
            app_id: self.app_id,
            bot_user_id: self.bot_user_id,
            connected_at: self.connected_at,
            connection_error: self.connection_error,
            updated_at: self.updated_at,
        }
    }

    pub fn deletion(&self) -> SlackAppDeletionRequested {
        SlackAppDeletionRequested {
            bot_id: self.bot_id,
            team_id: self.team_id.clone(),
            slack_app_id: self.id,
            repeats: 0,
        }
    }

    pub fn undeleted(self) -> SlackUndeletedAppListItem {
        SlackUndeletedAppListItem {
            bot_id: self.bot_id,
            app_id: self.app_id,
            failure_reason: self.failure_reason,
        }
    }
}

pub struct KnownMember {
    pub confirmed: bool,
    pub recheck_at: DateTime<Utc>,
}

pub struct CreatedApp {
    pub app_id: String,
    pub app_token_sealed: Option<String>,
    pub manifest_digest: String,
}

#[derive(Clone, PartialEq)]
pub struct ListeningApp {
    pub id: Uuid,
    pub app_id: String,
    pub app_token_sealed: String,
}

pub struct DisconnectedApp {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub team_id: String,
    pub app_id: String,
    pub responsible_user_id: String,
    pub connection_error: Option<String>,
    pub needs_person_since: DateTime<Utc>,
}

impl DisconnectedApp {
    pub fn event(self) -> Result<(String, PluginEvent)> {
        let since = self.needs_person_since.timestamp_micros();
        let key = format!("{}:{}:{since}", SlackAppDisconnected::NAME, self.id);
        let disconnected = SlackAppDisconnected {
            bot_id: self.bot_id,
            team_id: self.team_id,
            app_id: self.app_id,
            reason: self.connection_error.unwrap_or_else(|| MISSING_APP_TOKEN.to_owned()),
        };
        Ok((key.clone(), PluginEvent { key: Some(key), ..disconnected.event()? }))
    }
}

pub struct ReceivedEvent {
    pub id: i64,
    pub event: Json<PluginEvent>,
}

pub struct TurnMessage<'a> {
    pub team_id: &'a str,
    pub channel_id: &'a str,
    pub ts: &'a str,
    pub bot_id: Uuid,
    pub initiator_user_id: Option<Uuid>,
    pub reply_to_request_id: Option<Uuid>,
}

pub struct ReplyTarget {
    pub bot_id: Uuid,
    pub request_id: Uuid,
}
