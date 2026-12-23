use chrono::{DateTime, TimeDelta, Utc};
use slack_morphism::{SlackApiToken, SlackApiTokenValue};
use tanuki::prelude::*;
use tanuki::secrets::SecretSeal;

use crate::api::SlackApi;
use crate::errors::SlackError;
use crate::events::{SlackMessageReceived, SlackWorkspaceConnected, SlackWorkspaceRemovalRequested};
use crate::models::{Workspace, WorkspaceTokens};
use crate::queries;
use crate::schema::SlackWorkspaceCreate;
use crate::setup::Setup;
use crate::wire::TokenRotation;

const TOKEN_MARGIN: TimeDelta = TimeDelta::minutes(5);

#[derive(Service)]
pub struct Workspaces {
    db: Db,
    api: Dep<SlackApi>,
    seal: Dep<SecretSeal>,
    setup: Dep<Setup>,
    events: EventSink,
}

impl Workspaces {
    pub async fn grant(&self, grant: &SlackWorkspaceCreate) -> Result<Workspace> {
        self.setup.require()?;

        let rotated = self.api.rotate_token(&grant.refresh_token).await;
        let rotation = rotated.map_err(|error| SlackError::Grant { reason: error.to_string() })?;
        let tokens = self.sealed(&rotation)?;

        if let Some(known) = queries::find_workspace(&self.db, &tokens.team_id).await? {
            return queries::update_workspace_tokens(&self.db, known.id, &tokens).await;
        }

        let workspace = queries::create_workspace(&self.db, &tokens).await?;
        self.events
            .emit(SlackWorkspaceConnected { team_id: tokens.team_id, user_id: tokens.user_id })
            .await?;
        Ok(workspace)
    }

    pub async fn get(&self, team_id: &str) -> Result<Workspace> {
        let missing = || SlackError::WorkspaceNotFound { team_id: team_id.to_owned() };
        Ok(queries::find_workspace(&self.db, team_id).await?.ok_or_else(missing)?)
    }

    pub async fn request_removal(&self, team_id: &str) -> Result {
        let Workspace { team_id, .. } = self.get(team_id).await?;
        self.events.emit(SlackWorkspaceRemovalRequested { team_id }).await?;
        Ok(())
    }

    pub async fn choose_team(&self, team_id: Option<String>, origin: Option<&Occurrence>) -> Result<String> {
        if let Some(team_id) = team_id {
            return Ok(team_id);
        }

        if let Some(message) = origin.and_then(Occurrence::on::<SlackMessageReceived>) {
            return Ok(message.team_id.clone());
        }

        match &*queries::list_workspaces(&self.db).await? {
            [] => Err(SlackError::NoWorkspace.into()),
            [only] => Ok(only.team_id.clone()),
            several => Err(SlackError::TeamRequired { workspaces: several.len() }.into()),
        }
    }

    pub async fn config_token(&self, workspace_id: Uuid) -> Result<SlackApiToken> {
        let workspace = queries::get_workspace_for_update(&self.db, workspace_id).await?;

        if workspace.access_expires_at - TOKEN_MARGIN > Utc::now() {
            return Ok(token(self.seal.open(&workspace.access_token_sealed)?));
        }

        let rotation = self.api.rotate_token(&self.seal.open(&workspace.refresh_token_sealed)?).await?;
        queries::update_workspace_tokens(&self.db, workspace.id, &self.sealed(&rotation)?).await?;
        Ok(token(rotation.token))
    }

    fn sealed(&self, rotation: &TokenRotation) -> Result<WorkspaceTokens> {
        Ok(WorkspaceTokens {
            team_id: rotation.team_id.clone(),
            user_id: rotation.user_id.clone(),
            refresh_token_sealed: self.seal.seal(&rotation.refresh_token)?,
            access_token_sealed: self.seal.seal(&rotation.token)?,
            access_expires_at: DateTime::from_timestamp(rotation.exp, 0).unwrap_or_default(),
        })
    }
}

fn token(value: String) -> SlackApiToken {
    SlackApiToken::new(SlackApiTokenValue(value))
}
