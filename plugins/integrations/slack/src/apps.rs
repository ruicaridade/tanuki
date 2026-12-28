use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use slack_morphism::SlackApiToken;
use slack_morphism::api::SlackOAuthV2AccessTokenRequest;
use sqlx::PgConnection;
use tanuki_plugin::BotProfile;
use tanuki_plugin::protocol::{PluginBot, PluginEvent};
use tracing::warn;
use url::Url;
use uuid::Uuid;

use crate::defaults::default_subscriptions;
use crate::desk::{CALLBACK_PATH, Desk};
use crate::errors::{Failure, Result, SlackError};
use crate::events::{
    Event, SlackAppCreated, SlackAppDeleted, SlackAppDeletionFailed, SlackAppDeletionRequested,
    SlackAppFailed, SlackAppForgotten, SlackAppInstalled, SlackAppRequested, SlackMessageRequested,
    SlackReply, SlackWorkspaceRemoved,
};
use crate::manifest::{BOT_SCOPES, Manifest};
use crate::models::{App, AppCredentials};
use crate::queries;
use crate::schema::{SlackAppDetail, SlackAppStatus};
use crate::wire::AppCreation;
use crate::workspaces::Workspaces;

const AUTHORIZE_URL: &str = "https://slack.com/oauth/v2/authorize";
const APP_REDIRECT_URL: &str = "https://slack.com/app_redirect";
const INSTALL_LINK_LIFETIME: TimeDelta = TimeDelta::minutes(30);
const ANSWER_LIFETIME: TimeDelta = TimeDelta::days(7);
const ICON_SIZE: u32 = 1024;
const MINUTE: u64 = 60;
const DELETION_DELAYS: [Duration; 4] = [
    Duration::from_secs(MINUTE),
    Duration::from_secs(10 * MINUTE),
    Duration::from_secs(60 * MINUTE),
    Duration::from_secs(6 * 60 * MINUTE),
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InstallState {
    slack_app_id: Uuid,
    install_id: Uuid,
    issued_at: DateTime<Utc>,
}

pub struct Apps<'a> {
    pub desk: &'a Desk,
}

impl Apps<'_> {
    pub async fn list(&self, bot_id: Uuid) -> Result<Vec<SlackAppDetail>> {
        let mut found = Vec::new();

        for app in queries::list_bot_apps(&self.desk.db, bot_id).await? {
            found.push(self.describe(&app).await?);
        }

        Ok(found)
    }

    pub async fn connect(
        &self,
        bot_id: Uuid,
        team_id: &str,
        reply: Option<SlackReply>,
    ) -> Result<(SlackAppDetail, Vec<PluginEvent>)> {
        self.desk.require().await?;

        let app = self.prepare(bot_id, team_id).await?;
        let mut detail = self.describe(&app).await?;

        if reply.is_some() {
            detail.install_url = None;
        }

        if app.app_id.is_some() && reply.is_none() {
            return Ok((detail, Vec::new()));
        }

        let requested =
            SlackAppRequested { bot_id, team_id: team_id.to_owned(), slack_app_id: app.id, reply };
        Ok((detail, vec![requested.event()?]))
    }

    pub async fn create_requested(&self, request: &SlackAppRequested) -> Result<Vec<PluginEvent>> {
        let app = queries::find_app(&self.desk.db, request.slack_app_id).await.map_err(Failure::unwritten)?;
        let profile = self.find_profile(request.bot_id).await.map_err(Failure::unwritten)?;
        let (Some(mut app), Some(profile)) = (app, profile) else {
            return Ok(Vec::new());
        };
        let mut events = Vec::new();

        if app.app_id.is_none() && !app.awaits_deletion() {
            events.push(self.create(&app, &profile).await?);
            app = queries::get_app(&self.desk.db, app.id).await?;
        }

        let Some(reply) = &request.reply else {
            return Ok(events);
        };

        if let Some(text) = self.outcome(&app, &profile.bot.display_name).await? {
            let message = SlackMessageRequested {
                place: reply.place.clone(),
                text,
                initiator_user_id: reply.initiator_user_id,
                visible_to: reply.visible_to.clone(),
            };
            events.push(message.event()?);
        }

        Ok(events)
    }

    pub async fn install(&self, state: &str, code: Option<String>) -> Result<String> {
        let code = code.ok_or_else(|| SlackError::install("Slack didn't install the app"))?;
        let state = self.read_state(state).await?;
        let mut transaction = self.desk.db.begin().await?;

        let app = queries::find_app(&mut *transaction, state.slack_app_id).await?;
        let app = app.ok_or_else(|| SlackError::install("the bot's Slack app no longer exists"))?;

        if !queries::update_app_install(&mut *transaction, app.id, state.install_id).await? {
            return Err(SlackError::install("this install link was already used").into());
        }

        let (Some(client_id), Some(client_secret)) = (app.client_id, app.client_secret_sealed) else {
            return Err(SlackError::install("the bot's Slack app hasn't been created").into());
        };

        let request = SlackOAuthV2AccessTokenRequest::new(
            client_id.into(),
            self.desk.open(&client_secret).await?.into(),
            code.into(),
        )
        .with_redirect_uri(self.desk.url(CALLBACK_PATH)?.parse()?);
        let installed = self.desk.api.exchange_code(&request).await;
        let installed =
            installed.map_err(|error| SlackError::install(format!("Slack refused the install: {error}")))?;

        if app.app_id.as_ref() != Some(&installed.app_id.0) || app.team_id != installed.team.id.0 {
            return Err(SlackError::install("Slack installed a different app or workspace").into());
        }

        let bot_user = installed.bot_user_id.ok_or_else(|| SlackError::install("Slack added no bot user"))?;
        let token_sealed = self.desk.seal(&installed.access_token.0).await?;
        queries::update_app_installed(&mut *transaction, app.id, &token_sealed, &bot_user.0).await?;

        let landing = [("app", &installed.app_id.0), ("team", &app.team_id)];
        let landing = Url::parse_with_params(APP_REDIRECT_URL, landing)?;
        let installed =
            SlackAppInstalled { bot_id: app.bot_id, team_id: app.team_id, bot_user_id: bot_user.0 };
        let key = format!("{}:{}", SlackAppInstalled::NAME, state.install_id);
        self.desk.core.emit(vec![PluginEvent { key: Some(key), ..installed.event()? }]).await?;
        transaction.commit().await?;
        Ok(landing.into())
    }

    pub async fn sync(&self) -> Result<Vec<PluginEvent>> {
        let mut events = Vec::new();

        for app in queries::list_apps(&self.desk.db).await? {
            let profile = self.find_profile(app.bot_id).await?;

            let Some(profile) = profile.filter(|_| !app.awaits_deletion()) else {
                events.push(self.request_deletion(&app).await?);
                continue;
            };

            self.update(&app, &profile).await?;
            self.set_icon(&app, &profile).await?;

            if let (Some(bot_user_id), Some(_)) = (&app.bot_user_id, &app.bot_token_sealed) {
                self.subscribe_defaults(app.bot_id, &app.team_id, bot_user_id).await?;
            }
        }

        Ok(events)
    }

    pub async fn welcome(&self, installed: &SlackAppInstalled) -> Result {
        if self.desk.core.find_bot(installed.bot_id).await?.is_none() {
            return Ok(());
        }

        self.subscribe_defaults(installed.bot_id, &installed.team_id, &installed.bot_user_id).await
    }

    pub async fn update_all(&self, bot_id: Uuid) -> Result {
        let Some(profile) = self.find_profile(bot_id).await? else {
            return Ok(());
        };

        for app in queries::list_bot_apps(&self.desk.db, bot_id).await? {
            self.update(&app, &profile).await?;
        }

        Ok(())
    }

    pub async fn update_icons(&self, bot_id: Uuid) -> Result {
        let Some(profile) = self.find_profile(bot_id).await? else {
            return Ok(());
        };

        for app in queries::list_bot_apps(&self.desk.db, bot_id).await? {
            self.set_icon(&app, &profile).await?;
        }

        Ok(())
    }

    pub async fn delete_all(&self, bot_id: Uuid) -> Result<Vec<PluginEvent>> {
        let mut events = Vec::new();

        for app in queries::list_bot_apps(&self.desk.db, bot_id).await? {
            events.push(self.request_deletion(&app).await?);
        }

        Ok(events)
    }

    pub async fn remove_workspace(&self, team_id: &str, operation_id: Uuid) -> Result<Vec<PluginEvent>> {
        if let Some(answered) = queries::find_answered_call(&self.desk.db, operation_id).await? {
            return Ok(answered);
        }

        let mut transaction = self.desk.db.begin().await?;
        let Some(workspace) = queries::find_workspace(&mut *transaction, team_id).await? else {
            return Ok(Vec::new());
        };

        queries::update_workspace_removing(&mut *transaction, workspace.id).await?;
        let mut events = Vec::new();

        for app in queries::list_workspace_apps(&mut *transaction, workspace.id).await? {
            queries::update_app_awaiting_deletion(&mut *transaction, app.id, None).await?;
            events.push(app.deletion().event()?);
        }

        events.extend(finish_removal(&mut transaction, workspace.id).await?);
        record_answer(&mut transaction, operation_id, &events).await?;
        transaction.commit().await?;
        Ok(events)
    }

    pub async fn delete_requested(
        &self,
        request: &SlackAppDeletionRequested,
        operation_id: Uuid,
    ) -> Result<Vec<PluginEvent>> {
        if let Some(answered) = queries::find_answered_call(&self.desk.db, operation_id).await? {
            return Ok(answered);
        }

        let Some(app) = queries::find_app(&self.desk.db, request.slack_app_id).await? else {
            let answered = queries::find_answered_call(&self.desk.db, operation_id).await?;
            return Ok(answered.unwrap_or_default());
        };

        let (reason, passing) = match self.delete_remote(&app).await {
            Ok(()) => return self.record_deleted(app, operation_id).await,
            Err(Failure::Api(error)) => (error.to_string(), error.is_passing()),
            Err(Failure::Slack(error)) => (error.to_string(), false),
            Err(error) => return Err(error),
        };

        if let Some(delay) = DELETION_DELAYS.get(request.repeats).filter(|_| passing) {
            let kept = format!("Slack couldn't delete the app yet, so Tanuki will try again: {reason}");
            queries::update_app_awaiting_deletion(&self.desk.db, app.id, Some(&kept)).await?;

            let repeated = SlackAppDeletionRequested { repeats: request.repeats + 1, ..app.deletion() };
            let delay_seconds = Some(delay.as_secs());
            return Ok(vec![PluginEvent { delay_seconds, ..repeated.event()? }]);
        }

        let kept = format!("Slack didn't delete the app: {reason}");
        queries::update_app_awaiting_deletion(&self.desk.db, app.id, Some(&kept)).await?;

        let App { bot_id, team_id, app_id, .. } = app;
        let app_id = app_id.unwrap_or_default();
        warn!(app_id, reason, "slack app deletion failed");
        Ok(vec![SlackAppDeletionFailed { bot_id, team_id, app_id, reason }.event()?])
    }

    pub async fn forget_app(&self, team_id: &str, app_id: &str, forgotten_by: Uuid) -> Result {
        let workspace = Workspaces { desk: self.desk }.get(team_id).await?;
        let mut transaction = self.desk.db.begin().await?;
        queries::get_workspace_for_update(&mut *transaction, workspace.id).await?;

        let found = queries::find_app_by_app_id(&mut *transaction, app_id).await?;
        let app = found.filter(|app| app.team_id == team_id && app.awaits_deletion()).ok_or_else(|| {
            SlackError::AppNotFound { team_id: team_id.to_owned(), app_id: app_id.to_owned() }
        })?;

        let mut events = vec![forget(&mut transaction, app, forgotten_by).await?];
        events.extend(finish_removal(&mut transaction, workspace.id).await?);
        self.desk.core.emit(events).await?;
        Ok(transaction.commit().await?)
    }

    pub async fn forget_workspace(&self, team_id: &str, forgotten_by: Uuid) -> Result {
        let workspace = Workspaces { desk: self.desk }.get(team_id).await?;

        if !workspace.removing {
            return Err(SlackError::WorkspaceInUse { team_id: workspace.team_id }.into());
        }

        let mut transaction = self.desk.db.begin().await?;
        queries::get_workspace_for_update(&mut *transaction, workspace.id).await?;
        let mut events = Vec::new();

        for app in queries::list_workspace_apps(&mut *transaction, workspace.id).await? {
            events.push(forget(&mut transaction, app, forgotten_by).await?);
        }

        events.extend(finish_removal(&mut transaction, workspace.id).await?);
        self.desk.core.emit(events).await?;
        Ok(transaction.commit().await?)
    }

    async fn find_profile(&self, bot_id: Uuid) -> Result<Option<BotProfile>> {
        Ok(self.desk.core.describe_bot(bot_id).await?)
    }

    async fn prepare(&self, bot_id: Uuid, team_id: &str) -> Result<App> {
        let workspace = Workspaces { desk: self.desk }.get(team_id).await?;
        let mut transaction = self.desk.db.begin().await?;
        let workspace = queries::get_workspace_for_update(&mut *transaction, workspace.id).await?;

        if workspace.removing {
            return Err(SlackError::WorkspaceRemoving { team_id: workspace.team_id }.into());
        }

        queries::create_pending_app(&mut *transaction, bot_id, workspace.id).await?;
        let app = queries::get_bot_app(&mut *transaction, bot_id, team_id).await?;
        transaction.commit().await?;
        Ok(app)
    }

    async fn request_deletion(&self, app: &App) -> Result<PluginEvent> {
        queries::update_app_awaiting_deletion(&self.desk.db, app.id, None).await?;
        app.deletion().event()
    }

    async fn record_deleted(&self, app: App, operation_id: Uuid) -> Result<Vec<PluginEvent>> {
        let App { id, bot_id, workspace_id, team_id, app_id, .. } = app;
        let mut transaction = self.desk.db.begin().await?;
        queries::get_workspace_for_update(&mut *transaction, workspace_id).await?;

        if !queries::delete_app(&mut *transaction, id).await? {
            let answered = queries::find_answered_call(&mut *transaction, operation_id).await?;
            return Ok(answered.unwrap_or_default());
        }

        let mut events = vec![SlackAppDeleted { bot_id, team_id, app_id }.event()?];
        events.extend(finish_removal(&mut transaction, workspace_id).await?);
        record_answer(&mut transaction, operation_id, &events).await?;
        transaction.commit().await?;
        Ok(events)
    }

    async fn subscribe_defaults(&self, bot_id: Uuid, team_id: &str, bot_user_id: &str) -> Result {
        for subscription in default_subscriptions(team_id, bot_user_id) {
            self.desk.core.ensure_subscription(bot_id, &subscription).await?;
        }

        Ok(())
    }

    async fn create(&self, app: &App, profile: &BotProfile) -> Result<PluginEvent> {
        let (bot_id, team_id) = (app.bot_id, app.team_id.clone());
        let manifest = Manifest::build(profile, self.desk)?;

        let (token, AppCreation { app_id, credentials }) = match self.create_from(app, &manifest).await {
            Err(Failure::Api(error)) => {
                let reason = error.to_string();
                warn!(bot = profile.bot.name, reason, "slack app creation failed");
                queries::update_app_failed(&self.desk.db, app.id, &reason).await?;
                return SlackAppFailed { bot_id, team_id, reason }.event();
            }
            created => created?,
        };

        let credentials = AppCredentials {
            app_id: app_id.clone(),
            client_id: credentials.client_id,
            client_secret_sealed: self.desk.seal(&credentials.client_secret).await?,
            signing_secret_sealed: self.desk.seal(&credentials.signing_secret).await?,
            manifest_digest: manifest.digest(),
        };

        if !queries::update_app_credentials(&self.desk.db, app.id, &credentials).await? {
            self.desk.api.delete_app(&token, &app_id).await?;
            return Err(SlackError::WorkspaceRemoving { team_id }.into());
        }

        let created = queries::get_app(&self.desk.db, app.id).await?;

        if let Err(error) = self.set_icon(&created, profile).await {
            warn!(app_id, %error, "slack app has no icon yet");
        }

        SlackAppCreated { bot_id, team_id, app_id }.event()
    }

    async fn create_from(&self, app: &App, manifest: &Manifest) -> Result<(SlackApiToken, AppCreation)> {
        let workspaces = Workspaces { desk: self.desk };
        let token = workspaces.config_token(app.workspace_id).await.map_err(Failure::unwritten)?;
        let created = self.desk.api.create_app(&token, manifest).await?;
        Ok((token, created))
    }

    async fn update(&self, app: &App, profile: &BotProfile) -> Result {
        let Some(app_id) = self.manageable_id(app).await? else {
            return Ok(());
        };

        let manifest = Manifest::build(profile, self.desk)?;
        let digest = manifest.digest();

        if app.manifest_digest.as_ref() == Some(&digest) {
            return Ok(());
        }

        let updating = async {
            let token = Workspaces { desk: self.desk }.config_token(app.workspace_id).await?;
            Ok(self.desk.api.update_app(&token, app_id, &manifest).await?)
        };
        let Some(update) = tolerate(app_id, "update", updating).await? else {
            return Ok(());
        };
        let status = match update.permissions_updated {
            false => app.status,
            true if app.status.usable() => SlackAppStatus::Outdated,
            true => SlackAppStatus::Created,
        };

        queries::update_app_manifest(&self.desk.db, app.id, &digest, status).await
    }

    async fn set_icon(&self, app: &App, profile: &BotProfile) -> Result {
        let (Some(app_id), Some(digest)) = (self.manageable_id(app).await?, avatar_digest(&profile.bot))
        else {
            return Ok(());
        };

        if app.icon_digest.as_deref() == Some(digest) {
            return Ok(());
        }

        let image = self.desk.core.draw_avatar(&profile.avatar, ICON_SIZE).await?;
        let updating = async {
            let token = Workspaces { desk: self.desk }.config_token(app.workspace_id).await?;
            Ok(self.desk.api.set_icon(&token, app_id, &image).await?)
        };

        if tolerate(app_id, "icon update", updating).await?.is_some() {
            queries::update_app_icon(&self.desk.db, app.id, digest).await?;
        }

        Ok(())
    }

    async fn manageable_id<'a>(&self, app: &'a App) -> Result<Option<&'a String>> {
        match app.manageable_id() {
            Some(app_id) if self.desk.configured().await? => Ok(Some(app_id)),
            _ => Ok(None),
        }
    }

    async fn delete_remote(&self, app: &App) -> Result {
        let Some(app_id) = &app.app_id else {
            return Ok(());
        };

        self.desk.require().await?;
        let token = Workspaces { desk: self.desk }.config_token(app.workspace_id).await?;
        Ok(self.desk.api.delete_app(&token, app_id).await?)
    }

    async fn outcome(&self, app: &App, name: &str) -> Result<Option<String>> {
        Ok(match (app.status, self.install_url(app).await?) {
            (SlackAppStatus::Failed, _) => {
                let reason = app.failure_reason.as_deref().unwrap_or("Slack gave no reason");
                Some(format!("I couldn't create {name}'s Slack app: {reason}"))
            }
            (SlackAppStatus::AwaitingDeletion, _) => Some(format!(
                "{name}'s Slack app is waiting to be deleted, so it can't be installed again yet."
            )),
            (SlackAppStatus::Installed, _) | (SlackAppStatus::Outdated, None) => {
                Some(format!("{name}'s Slack app is already installed."))
            }
            (SlackAppStatus::Outdated, Some(url)) => Some(format!(
                "{name}'s Slack app works, but it needs reinstalling to grant new permissions. \
                A Slack admin needs to open this link within 30 minutes: {url}"
            )),
            (SlackAppStatus::Pending | SlackAppStatus::Created, url) => url.map(|url| {
                format!(
                    "{name}'s Slack app is ready. A Slack admin needs to open this link within 30 minutes \
                    to install it: {url}"
                )
            }),
        })
    }

    async fn describe(&self, app: &App) -> Result<SlackAppDetail> {
        Ok(SlackAppDetail {
            team_id: app.team_id.clone(),
            status: app.status,
            failure_reason: app.failure_reason.clone(),
            app_id: app.app_id.clone(),
            bot_user_id: app.bot_user_id.clone(),
            install_url: self.install_url(app).await?,
            updated_at: app.updated_at,
        })
    }

    async fn install_url(&self, app: &App) -> Result<Option<String>> {
        let Some(client_id) = app.client_id.as_ref().filter(|_| app.status.installable()) else {
            return Ok(None);
        };

        if !self.desk.configured().await? {
            return Ok(None);
        }

        let state = InstallState { slack_app_id: app.id, install_id: app.install_id, issued_at: Utc::now() };
        let query = [
            ("client_id", client_id),
            ("scope", &BOT_SCOPES.join(",")),
            ("redirect_uri", &self.desk.url(CALLBACK_PATH)?),
            ("state", &self.desk.seal(&serde_json::to_string(&state)?).await?),
            ("team", &app.team_id),
        ];
        Ok(Some(Url::parse_with_params(AUTHORIZE_URL, query)?.into()))
    }

    async fn read_state(&self, state: &str) -> Result<InstallState> {
        let opened = self.desk.try_open(state).await?;
        let state: Option<InstallState> = opened.and_then(|opened| serde_json::from_str(&opened).ok());
        let state = state.filter(|state| Utc::now() - state.issued_at <= INSTALL_LINK_LIFETIME);
        Ok(state.ok_or_else(|| SlackError::install("the install link is invalid or has expired"))?)
    }
}

async fn forget(db: &mut PgConnection, app: App, forgotten_by: Uuid) -> Result<PluginEvent> {
    let App { id, bot_id, team_id, app_id, .. } = app;

    queries::delete_app(db, id).await?;
    let key = Some(format!("{}:{id}", SlackAppForgotten::NAME));
    Ok(PluginEvent { key, ..SlackAppForgotten { bot_id, team_id, app_id, forgotten_by }.event()? })
}

async fn finish_removal(db: &mut PgConnection, workspace_id: Uuid) -> Result<Option<PluginEvent>> {
    let Some(workspace) = queries::find_removing_workspace(&mut *db, workspace_id).await? else {
        return Ok(None);
    };

    if queries::exists_workspace_app(&mut *db, workspace.id).await? {
        return Ok(None);
    }

    queries::delete_workspace(&mut *db, workspace.id).await?;
    queries::delete_members(&mut *db, &workspace.team_id).await?;
    let key = Some(format!("{}:{}", SlackWorkspaceRemoved::NAME, workspace.id));
    Ok(Some(PluginEvent { key, ..SlackWorkspaceRemoved { team_id: workspace.team_id }.event()? }))
}

async fn record_answer(db: &mut PgConnection, operation_id: Uuid, events: &[PluginEvent]) -> Result {
    queries::delete_answered_calls(&mut *db, Utc::now() - ANSWER_LIFETIME).await?;
    queries::create_answered_call(&mut *db, operation_id, events).await
}

fn avatar_digest(bot: &PluginBot) -> Option<&str> {
    bot.avatar_url.as_deref()?.rsplit('/').next()?.strip_suffix(".png")
}

async fn tolerate<T>(app_id: &str, step: &str, work: impl Future<Output = Result<T>>) -> Result<Option<T>> {
    match work.await {
        Err(Failure::Api(error)) => {
            warn!(app_id, step, %error, "slack app management failed");
            Ok(None)
        }
        done => done.map(Some),
    }
}
