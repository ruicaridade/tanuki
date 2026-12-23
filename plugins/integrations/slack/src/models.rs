use chrono::{DateTime, Utc};
use tanuki::prelude::*;

use crate::events::SlackAppDeletionRequested;
use crate::schema::{
    SlackAppStatus, SlackUndeletedAppListItem, SlackWorkspaceDetail, SlackWorkspaceListItem,
};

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

    pub fn list_item(self, undeleted_apps: Vec<SlackUndeletedAppListItem>) -> SlackWorkspaceListItem {
        SlackWorkspaceListItem {
            team_id: self.team_id,
            user_id: self.user_id,
            created_at: self.created_at,
            removing: self.removing,
            undeleted_apps,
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
    pub client_id: Option<String>,
    pub client_secret_sealed: Option<String>,
    pub signing_secret_sealed: Option<String>,
    pub manifest_digest: Option<String>,
    pub icon_digest: Option<String>,
    pub bot_token_sealed: Option<String>,
    pub bot_user_id: Option<String>,
    pub install_id: Uuid,
    pub updated_at: DateTime<Utc>,
}

impl App {
    pub fn awaits_deletion(&self) -> bool {
        self.status == SlackAppStatus::AwaitingDeletion
    }

    pub fn manageable_id(&self) -> Option<&String> {
        self.app_id.as_ref().filter(|_| !self.awaits_deletion())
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

pub struct AppCredentials {
    pub app_id: String,
    pub client_id: String,
    pub client_secret_sealed: String,
    pub signing_secret_sealed: String,
    pub manifest_digest: String,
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
