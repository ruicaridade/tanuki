use std::collections::HashMap;

use chrono::{DateTime, TimeDelta, Utc};
use slack_morphism::{SlackApiToken, SlackApiTokenValue};
use tanuki_plugin::protocol::PluginEvent;
use uuid::Uuid;

use crate::desk::Desk;
use crate::errors::{Result, SlackError};
use crate::events::{Event, SlackMessageReceived, SlackWorkspaceConnected, SlackWorkspaceRemovalRequested};
use crate::models::{Workspace, WorkspaceTokens};
use crate::queries;
use crate::schema::{SlackUndeletedAppListItem, SlackWorkspaceCreate, SlackWorkspaceListItem};
use crate::wire::TokenRotation;

const TOKEN_MARGIN: TimeDelta = TimeDelta::minutes(5);

pub struct Workspaces<'a> {
    pub desk: &'a Desk,
}

impl Workspaces<'_> {
    pub async fn grant(&self, grant: &SlackWorkspaceCreate) -> Result<Workspace> {
        self.desk.require().await?;

        let rotated = self.desk.api.rotate_token(&grant.refresh_token).await;
        let rotation = rotated.map_err(|error| SlackError::Grant { reason: error.to_string() })?;
        let tokens = self.sealed(&rotation).await?;

        let mut transaction = self.desk.db.begin().await?;

        let (workspace, events) = match queries::find_workspace(&mut *transaction, &tokens.team_id).await? {
            Some(known) => {
                let workspace =
                    queries::update_workspace_tokens(&mut *transaction, known.id, &tokens).await?;
                let apps = queries::list_workspace_apps(&mut *transaction, workspace.id).await?;
                let undeleted = apps.iter().filter(|app| app.awaits_deletion());
                let retried: Result<Vec<_>> = undeleted.map(|app| app.deletion().event()).collect();
                (workspace, retried?)
            }
            None => {
                let workspace = queries::create_workspace(&mut *transaction, &tokens).await?;
                let connected = SlackWorkspaceConnected { team_id: tokens.team_id, user_id: tokens.user_id };
                (workspace, vec![connected.event()?])
            }
        };

        if !events.is_empty() {
            self.desk.core.emit(events).await?;
        }

        transaction.commit().await?;
        Ok(workspace)
    }

    pub async fn list(&self) -> Result<Vec<SlackWorkspaceListItem>> {
        let mut undeleted: HashMap<Uuid, Vec<SlackUndeletedAppListItem>> = HashMap::new();

        for app in queries::list_undeleted_apps(&self.desk.db).await? {
            undeleted.entry(app.workspace_id).or_default().push(app.undeleted());
        }

        let found = queries::list_workspaces(&self.desk.db).await?;
        Ok(found
            .into_iter()
            .map(|workspace| {
                let apps = undeleted.remove(&workspace.id).unwrap_or_default();
                workspace.list_item(apps)
            })
            .collect())
    }

    pub async fn get(&self, team_id: &str) -> Result<Workspace> {
        let missing = || SlackError::WorkspaceNotFound { team_id: team_id.to_owned() };
        Ok(queries::find_workspace(&self.desk.db, team_id).await?.ok_or_else(missing)?)
    }

    pub async fn request_removal(&self, team_id: &str) -> Result<PluginEvent> {
        let Workspace { team_id, .. } = self.get(team_id).await?;
        SlackWorkspaceRemovalRequested { team_id }.event()
    }

    pub async fn choose_team(
        &self,
        team_id: Option<String>,
        origin: Option<&SlackMessageReceived>,
    ) -> Result<String> {
        if let Some(team_id) = team_id {
            return Ok(team_id);
        }

        if let Some(message) = origin {
            return Ok(message.team_id.clone());
        }

        match &*queries::list_workspaces(&self.desk.db).await? {
            [] => Err(SlackError::NoWorkspace.into()),
            [only] => Ok(only.team_id.clone()),
            several => Err(SlackError::TeamRequired { workspaces: several.len() }.into()),
        }
    }

    pub async fn config_token(&self, workspace_id: Uuid) -> Result<SlackApiToken> {
        let workspace = queries::get_workspace(&self.desk.db, workspace_id).await?;

        if is_fresh(&workspace) {
            return Ok(token(self.desk.open(&workspace.access_token_sealed).await?));
        }

        let mut transaction = self.desk.db.begin().await?;
        let workspace = queries::get_workspace_for_update(&mut *transaction, workspace_id).await?;

        if is_fresh(&workspace) {
            return Ok(token(self.desk.open(&workspace.access_token_sealed).await?));
        }

        let refresh_token = self.desk.open(&workspace.refresh_token_sealed).await?;
        let rotation = self.desk.api.rotate_token(&refresh_token).await?;
        let tokens = self.sealed(&rotation).await?;
        queries::update_workspace_tokens(&mut *transaction, workspace.id, &tokens).await?;
        transaction.commit().await?;
        Ok(token(rotation.token))
    }

    async fn sealed(&self, rotation: &TokenRotation) -> Result<WorkspaceTokens> {
        Ok(WorkspaceTokens {
            team_id: rotation.team_id.clone(),
            user_id: rotation.user_id.clone(),
            refresh_token_sealed: self.desk.seal(&rotation.refresh_token).await?,
            access_token_sealed: self.desk.seal(&rotation.token).await?,
            access_expires_at: DateTime::from_timestamp(rotation.exp, 0).unwrap_or_default(),
        })
    }
}

fn is_fresh(workspace: &Workspace) -> bool {
    workspace.access_expires_at - TOKEN_MARGIN > Utc::now()
}

fn token(value: String) -> SlackApiToken {
    SlackApiToken::new(SlackApiTokenValue(value))
}
