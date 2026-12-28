use std::collections::BTreeMap;
use std::time::Duration;

use chrono::{TimeDelta, Utc};
use slack_morphism::{SlackApiToken, SlackApiTokenValue};
use sqlx::PgConnection;
use tanuki_plugin::BotProfile;
use tanuki_plugin::protocol::{PluginBot, PluginEvent};
use tracing::warn;
use uuid::Uuid;

use crate::api::TokenIdentity;
use crate::defaults::default_subscriptions;
use crate::desk::Desk;
use crate::errors::{Failure, Result, SlackApiError, SlackError};
use crate::events::{
    Event, Place, SlackAppCreated, SlackAppDeleted, SlackAppDeletionFailed, SlackAppDeletionRequested,
    SlackAppFailed, SlackAppForgotten, SlackAppInstalled, SlackAppRequested, SlackAppSwitchRequested,
    SlackDisconnectionNoticeRequested, SlackMessageRequested, SlackReply, SlackWorkspaceRemoved,
};
use crate::manifest::{BOT_SCOPES, Manifest};
use crate::messenger::Messenger;
use crate::models::{App, CreatedApp, MISSING_APP_TOKEN};
use crate::queries;
use crate::schema::{SlackAppDetail, SlackAppStatus};
use crate::wire::{AppCreation, TokenOwner};
use crate::workspaces::Workspaces;

const APP_TOKEN: &str = "app token";
const BOT_TOKEN: &str = "bot token";
const WORKSPACE_GRANT: &str = "workspace grant";
const TOKEN_KIND_REFUSED: &str = "not_allowed_token_type";
const ANSWER_LIFETIME: TimeDelta = TimeDelta::days(7);
const ICON_SIZE: u32 = 1024;
const MINUTE: u64 = 60;
const DELETION_DELAYS: [Duration; 4] = [
    Duration::from_secs(MINUTE),
    Duration::from_secs(10 * MINUTE),
    Duration::from_secs(60 * MINUTE),
    Duration::from_secs(6 * 60 * MINUTE),
];

pub struct Apps<'a> {
    pub desk: &'a Desk,
}

impl Apps<'_> {
    pub async fn list(&self, bot_id: Uuid) -> Result<Vec<SlackAppDetail>> {
        let apps = queries::list_bot_apps(&self.desk.db, bot_id).await?;
        Ok(apps.into_iter().map(App::detail).collect())
    }

    pub async fn connect(
        &self,
        bot_id: Uuid,
        team_id: &str,
        reply: Option<SlackReply>,
    ) -> Result<(SlackAppDetail, Vec<PluginEvent>)> {
        self.desk.require().await?;

        let app = self.prepare(bot_id, team_id).await?;
        let mut events = Vec::new();

        if app.app_id.is_none() || reply.is_some() {
            let team_id = team_id.to_owned();
            events.push(SlackAppRequested { bot_id, team_id, slack_app_id: app.id, reply }.event()?);
        }

        Ok((app.detail(), events))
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

        if let Some(text) = self.outcome(&app, &profile.bot.display_name) {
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

    pub async fn add_bot_token(
        &self,
        bot_id: Uuid,
        team_id: &str,
        token: &str,
        email: Option<&str>,
    ) -> Result<SlackAppDetail> {
        self.desk.require().await?;
        let app = self.find_created(bot_id, team_id).await?;
        let refused = |error: SlackApiError| SlackError::token(error.explain(BOT_TOKEN));

        let TokenIdentity { owner, scopes } = self.desk.api.identify(token).await.map_err(refused)?;

        if owner.team_id.as_ref() != Some(&app.team_id) {
            return Err(SlackError::token("that token belongs to another Slack workspace").into());
        }

        let (Some(bot_user_id), Some(slack_bot_id)) = (owner.user_id, owner.bot_id) else {
            return Err(SlackError::token("that token belongs to no bot").into());
        };

        let missing: Vec<_> =
            BOT_SCOPES.into_iter().filter(|scope| !scopes.iter().any(|known| known == scope)).collect();

        if !missing.is_empty() {
            let reason = format!("the app needs reinstalling in Slack; it lacks {}", missing.join(", "));
            return Err(SlackError::token(reason).into());
        }

        let api_token = SlackApiToken::new(SlackApiTokenValue(token.to_owned()));
        let owner = self.desk.api.find_app_of_bot(&api_token, &slack_bot_id).await.map_err(refused)?;

        if app.app_id.as_ref() != Some(&owner) {
            return Err(SlackError::token("that token belongs to another Slack app").into());
        }

        let installer = match email {
            Some(email) => self.desk.api.find_member_by_email(&api_token, email).await.ok(),
            None => None,
        };
        let installer = installer.filter(|member| member.confirmed_email(&app.team_id).is_some());
        let sealed = self.desk.seal(token).await?;
        let mut transaction = self.desk.db.begin().await?;

        let installed = queries::update_app_installed(
            &mut *transaction,
            app.id,
            &sealed,
            &bot_user_id,
            installer.as_ref().map(|member| &*member.id),
        );

        if !installed.await? {
            return Err(SlackError::BotAppNotFound { team_id: app.team_id }.into());
        }

        let installed = SlackAppInstalled { bot_id, team_id: app.team_id, bot_user_id };
        self.desk.core.emit(vec![installed.event()?]).await?;
        transaction.commit().await?;
        self.desk.signals.apps.notify_one();
        Ok(queries::get_app(&self.desk.db, app.id).await?.detail())
    }

    pub async fn add_app_token(&self, bot_id: Uuid, team_id: &str, token: &str) -> Result<SlackAppDetail> {
        self.desk.require().await?;
        let app = self.find_created(bot_id, team_id).await?;

        match self.desk.api.identify(token).await {
            Ok(TokenIdentity { owner: TokenOwner { app_id: Some(owner), .. }, .. })
                if app.app_id.as_ref() != Some(&owner) =>
            {
                return Err(SlackError::ForeignAppToken.into());
            }
            Err(error) if error.to_string() != TOKEN_KIND_REFUSED => {
                return Err(SlackError::token(error.explain(APP_TOKEN)).into());
            }
            _ => {}
        }

        let sealed = self.desk.seal(token).await?;
        let mut transaction = self.desk.db.begin().await?;

        if !queries::update_app_token(&mut *transaction, app.id, &sealed).await? {
            return Err(SlackError::BotAppNotFound { team_id: app.team_id }.into());
        }

        let switch = SlackAppSwitchRequested { bot_id, team_id: app.team_id, slack_app_id: app.id };
        self.desk.core.emit(vec![switch.event()?]).await?;
        transaction.commit().await?;
        self.desk.signals.apps.notify_one();
        Ok(queries::get_app(&self.desk.db, app.id).await?.detail())
    }

    pub async fn switch(&self, request: &SlackAppSwitchRequested, final_attempt: bool) -> Result {
        let Some(app) = queries::find_app(&self.desk.db, request.slack_app_id).await? else {
            return Ok(());
        };
        let Some(profile) = self.find_profile(app.bot_id).await? else {
            return Ok(());
        };

        if app.needs_app_token() {
            return if final_attempt { Ok(()) } else { Err(SlackError::AppTokenMissing.into()) };
        }

        match self.update_remote(&app, &profile).await {
            Err(error) if final_attempt || error.needs_person() => {
                let reason = format!("Socket Mode isn't on yet. {}", error.explain(WORKSPACE_GRANT));
                warn!(app_id = app.app_id, reason, "slack app switch failed");
                queries::update_app_switch_failed(&self.desk.db, app.id, &reason).await
            }
            switched => switched,
        }
    }

    pub async fn post_disconnection_notice(
        &self,
        notice: SlackDisconnectionNoticeRequested,
    ) -> Result<Vec<PluginEvent>> {
        let SlackDisconnectionNoticeRequested { bot_id, team_id, user_id, app_ids } = notice;
        let Some(problems) = self.describe_problems(&app_ids).await.map_err(Failure::unwritten)? else {
            return Ok(Vec::new());
        };

        let dashboard = self.dashboard(&team_id);
        let text = format!("{problems}\n\nSomeone who can edit the bot can fix this in {dashboard}");
        let place = Place { bot_id, team_id, channel_id: user_id, thread_ts: None };
        Ok(vec![Messenger { desk: self.desk }.post_message(place, &text, None, None).await?])
    }

    async fn describe_problems(&self, app_ids: &[String]) -> Result<Option<String>> {
        let mut names_by_reason: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for app in queries::list_apps_by_app_ids(&self.desk.db, app_ids).await? {
            if !app.needs_person() {
                continue;
            }

            if let Some(bot) = self.desk.core.find_bot(app.bot_id).await? {
                let reason = app.connection_error.unwrap_or_else(|| MISSING_APP_TOKEN.to_owned());
                names_by_reason.entry(reason).or_default().push(bot.display_name);
            }
        }

        let problems: Vec<_> = names_by_reason
            .iter()
            .map(|(reason, names)| {
                let reason = reason.trim_end_matches('.');
                format!("{} can't read messages in Slack: {reason}.", list_names(names))
            })
            .collect();
        Ok((!problems.is_empty()).then(|| problems.join("\n\n")))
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
        self.desk.signals.apps.notify_one();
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

    async fn find_created(&self, bot_id: Uuid, team_id: &str) -> Result<App> {
        let app = queries::find_bot_app(&self.desk.db, bot_id, team_id).await?;
        let app = app.filter(|app| app.manageable_id().is_some());
        Ok(app.ok_or_else(|| SlackError::BotAppNotFound { team_id: team_id.to_owned() })?)
    }

    async fn request_deletion(&self, app: &App) -> Result<PluginEvent> {
        queries::update_app_awaiting_deletion(&self.desk.db, app.id, None).await?;
        self.desk.signals.apps.notify_one();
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
        let manifest = Manifest::build(profile)?;

        let (token, AppCreation { app_id, app_token }) = match self.create_from(app, &manifest).await {
            Err(Failure::Api(error)) => {
                let reason = error.explain(WORKSPACE_GRANT);
                warn!(bot = profile.bot.name, reason, "slack app creation failed");
                queries::update_app_failed(&self.desk.db, app.id, &reason).await?;
                return SlackAppFailed { bot_id, team_id, reason }.event();
            }
            created => created?,
        };

        let app_token_sealed = match app_token {
            Some(app_token) => Some(self.desk.seal(&app_token).await?),
            None => None,
        };
        let created =
            CreatedApp { app_id: app_id.clone(), app_token_sealed, manifest_digest: manifest.digest() };

        if !queries::update_app_created(&self.desk.db, app.id, &created).await? {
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
        let app_id = app.app_id.as_deref().unwrap_or_default();
        tolerate(app_id, "update", self.update_remote(app, profile)).await.map(drop)
    }

    async fn update_remote(&self, app: &App, profile: &BotProfile) -> Result {
        let Some(app_id) = self.manageable_id(app).await?.filter(|_| app.app_token_sealed.is_some()) else {
            return Ok(());
        };

        let manifest = Manifest::build(profile)?;
        let digest = manifest.digest();

        if app.socket_mode && app.manifest_digest.as_ref() == Some(&digest) {
            return Ok(());
        }

        let token = Workspaces { desk: self.desk }.config_token(app.workspace_id).await?;
        let update = self.desk.api.update_app(&token, app_id, &manifest).await?;
        let status = match update.permissions_updated {
            false => app.status,
            true if app.status.usable() => SlackAppStatus::Outdated,
            true => SlackAppStatus::Created,
        };

        queries::update_app_manifest(&self.desk.db, app.id, &digest, status).await?;
        self.desk.signals.apps.notify_one();
        Ok(())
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

    fn dashboard(&self, team_id: &str) -> String {
        match self.desk.dashboard_url(team_id) {
            Some(url) => format!("Tanuki's dashboard: {url}"),
            None => "Tanuki's dashboard, under Connections.".to_owned(),
        }
    }

    fn outcome(&self, app: &App, name: &str) -> Option<String> {
        let dashboard = self.dashboard(&app.team_id);

        Some(match app.status {
            SlackAppStatus::Failed => {
                let reason = app.failure_reason.as_deref().unwrap_or("Slack gave no reason");
                format!("I couldn't create {name}'s Slack app: {reason}")
            }
            SlackAppStatus::AwaitingDeletion => {
                format!("{name}'s Slack app is waiting to be deleted, so it can't be installed again yet.")
            }
            SlackAppStatus::Installed | SlackAppStatus::Outdated if app.needs_app_token() => {
                format!("{name}'s Slack app can't read messages until it gets an app token in {dashboard}")
            }
            SlackAppStatus::Installed => format!("{name}'s Slack app is already installed."),
            SlackAppStatus::Outdated => format!(
                "{name}'s Slack app works, but it needs reinstalling to grant new permissions. Do that from \
                {dashboard}"
            ),
            SlackAppStatus::Created => {
                format!(
                    "{name}'s Slack app is ready. Someone who can edit the bot can install it from {dashboard}"
                )
            }
            SlackAppStatus::Pending => return None,
        })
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

fn list_names(names: &[String]) -> String {
    match names {
        [others @ .., last] if !others.is_empty() => format!("{} and {last}", others.join(", ")),
        names => names.concat(),
    }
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
