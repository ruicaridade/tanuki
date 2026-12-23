use chrono::TimeDelta;
use slack_morphism::api::SlackOAuthV2AccessTokenRequest;
use tanuki::avatars;
use tanuki::prelude::*;
use tanuki::queries::bot as bots;
use tanuki::schema::avatar::BotAvatar;
use tanuki::secrets::SecretSeal;
use tanuki::services::{Author, Subscriptions};
use tanuki::tracing::warn;
use url::Url;

use crate::NAME;
use crate::api::SlackApi;
use crate::defaults::default_subscriptions;
use crate::errors::{SlackApiError, SlackError};
use crate::events::{
    SlackAppCreated, SlackAppDeleted, SlackAppDeletionFailed, SlackAppFailed, SlackAppInstalled,
    SlackAppRequested, SlackMessageRequested, SlackReply, SlackWorkspaceRemoved,
};
use crate::manifest::{BOT_SCOPES, Manifest};
use crate::models::{App, AppCredentials};
use crate::queries;
use crate::schema::{SlackAppDetail, SlackAppStatus};
use crate::setup::{CALLBACK_PATH, Setup};
use crate::wire::AppCreation;
use crate::workspaces::Workspaces;

const AUTHORIZE_URL: &str = "https://slack.com/oauth/v2/authorize";
const APP_REDIRECT_URL: &str = "https://slack.com/app_redirect";
const INSTALL_LINK_LIFETIME: TimeDelta = TimeDelta::minutes(30);
const ICON_SIZE: u32 = 1024;

#[derive(Service)]
pub struct Apps {
    db: Db,
    api: Dep<SlackApi>,
    seal: Dep<SecretSeal>,
    setup: Dep<Setup>,
    workspaces: Dep<Workspaces>,
    subscriptions: Dep<dyn Subscriptions>,
    events: EventSink,
}

impl Apps {
    pub async fn list(&self, bot: &Bot) -> Result<Vec<SlackAppDetail>> {
        let apps = queries::list_bot_apps(&self.db, bot.id).await?;
        apps.iter().map(|app| self.describe(app)).collect()
    }

    pub async fn connect(
        &self,
        bot: &Bot,
        team_id: &str,
        reply: Option<SlackReply>,
    ) -> Result<SlackAppDetail> {
        self.setup.require()?;

        let workspace = self.workspaces.get(team_id).await?;
        queries::create_pending_app(&self.db, bot.id, workspace.id).await?;
        let app = queries::get_bot_app(&self.db, bot.id, team_id).await?;

        let mut detail = self.describe(&app)?;

        if reply.is_some() {
            detail.install_url = None;
        }

        if app.app_id.is_none() || reply.is_some() {
            let requested = SlackAppRequested {
                bot_id: bot.id,
                team_id: team_id.to_owned(),
                slack_app_id: app.id,
                reply,
            };
            self.events.emit(requested).await?;
        }

        Ok(detail)
    }

    pub async fn create_requested(&self, request: &SlackAppRequested) -> Result {
        let (Some(mut app), Some(bot)) = (
            queries::find_app(&self.db, request.slack_app_id).await?,
            bots::find_bot_by_id(&self.db, request.bot_id).await?,
        ) else {
            return Ok(());
        };

        if app.app_id.is_none() {
            self.create(&app, &bot).await?;
            app = queries::get_app(&self.db, app.id).await?;
        }

        if let (Some(reply), Some(text)) = (&request.reply, self.outcome(&app, &bot)?) {
            let message = SlackMessageRequested {
                place: reply.place.clone(),
                text,
                initiator_user_id: reply.initiator_user_id,
                visible_to: reply.visible_to.clone(),
            };
            self.events.emit(message).await?;
        }

        Ok(())
    }

    pub async fn install(&self, state: &str, code: Option<String>) -> Result<String> {
        let code = code.ok_or_else(|| SlackError::install("Slack didn't install the app"))?;
        let app = queries::find_app(&self.db, self.read_state(state)?).await?;
        let app = app.ok_or_else(|| SlackError::install("the bot's Slack app no longer exists"))?;

        let (Some(client_id), Some(client_secret)) = (app.client_id, app.client_secret_sealed) else {
            return Err(SlackError::install("the bot's Slack app hasn't been created").into());
        };

        let request = SlackOAuthV2AccessTokenRequest::new(
            client_id.into(),
            self.seal.open(&client_secret)?.into(),
            code.into(),
        )
        .with_redirect_uri(self.setup.url(CALLBACK_PATH)?.parse()?);
        let installed = self
            .api
            .exchange_code(&request)
            .await
            .map_err(|error| SlackError::install(format!("Slack refused the install: {error}")))?;

        if app.app_id.as_ref() != Some(&installed.app_id.0) || app.team_id != installed.team.id.0 {
            return Err(SlackError::install("Slack installed a different app or workspace").into());
        }

        let bot_user = installed.bot_user_id.ok_or_else(|| SlackError::install("Slack added no bot user"))?;
        let token_sealed = self.seal.seal(&installed.access_token.0)?;
        queries::update_app_installed(&self.db, app.id, &token_sealed, &bot_user.0).await?;

        let landing = [("app", &installed.app_id.0), ("team", &app.team_id)];
        let landing = Url::parse_with_params(APP_REDIRECT_URL, landing)?;
        let installed =
            SlackAppInstalled { bot_id: app.bot_id, team_id: app.team_id, bot_user_id: bot_user.0 };
        self.events.emit(installed).await?;
        Ok(landing.into())
    }

    pub async fn sync(&self) -> Result {
        for app in queries::list_apps(&self.db).await? {
            let Some(bot) = bots::find_bot_by_id(&self.db, app.bot_id).await? else {
                self.delete(app).await?;
                continue;
            };

            self.update(&app, &bot).await?;
            self.set_icon(&app, &bot.avatar).await?;

            if let (Some(bot_user_id), Some(_)) = (&app.bot_user_id, &app.bot_token_sealed) {
                self.subscribe_defaults(&bot, &app.team_id, bot_user_id).await?;
            }
        }

        Ok(())
    }

    pub async fn welcome(&self, installed: &SlackAppInstalled) -> Result {
        let Some(bot) = bots::find_bot_by_id(&self.db, installed.bot_id).await? else {
            return Ok(());
        };

        self.subscribe_defaults(&bot, &installed.team_id, &installed.bot_user_id).await
    }

    pub async fn update_all(&self, bot_id: Uuid) -> Result {
        let Some(bot) = bots::find_bot_by_id(&self.db, bot_id).await? else {
            return Ok(());
        };

        for app in queries::list_bot_apps(&self.db, bot_id).await? {
            self.update(&app, &bot).await?;
        }

        Ok(())
    }

    pub async fn update_icons(&self, bot_id: Uuid, avatar: &BotAvatar) -> Result {
        for app in queries::list_bot_apps(&self.db, bot_id).await? {
            self.set_icon(&app, avatar).await?;
        }

        Ok(())
    }

    pub async fn delete_all(&self, bot_id: Uuid) -> Result {
        for app in queries::list_bot_apps(&self.db, bot_id).await? {
            self.delete(app).await?;
        }

        Ok(())
    }

    pub async fn remove_workspace(&self, team_id: &str) -> Result {
        let Some(workspace) = queries::find_workspace(&self.db, team_id).await? else {
            return Ok(());
        };

        let mut kept = false;

        for app in queries::list_workspace_apps(&self.db, workspace.id).await? {
            kept |= !self.delete(app).await?;
        }

        if kept {
            return Ok(());
        }

        queries::delete_workspace(&self.db, workspace.id).await?;
        self.events.emit(SlackWorkspaceRemoved { team_id: workspace.team_id }).await?;
        Ok(())
    }

    async fn subscribe_defaults(&self, bot: &Bot, team_id: &str, bot_user_id: &str) -> Result {
        for draft in default_subscriptions(team_id, bot_user_id) {
            self.subscriptions.ensure(bot, draft, &Author::system(NAME)).await?;
        }

        Ok(())
    }

    async fn create(&self, app: &App, bot: &Bot) -> Result {
        let team_id = app.team_id.clone();
        let manifest = Manifest::build(bot, &self.setup)?;

        let AppCreation { app_id, credentials } = match self.create_from(app, &manifest).await {
            Err(error) if error.is::<SlackApiError>() => {
                let reason = error.to_string();
                warn!(bot = bot.name, reason, "slack app creation failed");
                queries::update_app_failed(&self.db, app.id, &reason).await?;
                self.events.emit(SlackAppFailed { bot_id: bot.id, team_id, reason }).await?;
                return Ok(());
            }
            created => created?,
        };

        let credentials = AppCredentials {
            app_id: app_id.clone(),
            client_id: credentials.client_id,
            client_secret_sealed: self.seal.seal(&credentials.client_secret)?,
            signing_secret_sealed: self.seal.seal(&credentials.signing_secret)?,
            manifest_digest: manifest.digest(),
        };
        queries::update_app_credentials(&self.db, app.id, &credentials).await?;
        self.events.emit(SlackAppCreated { bot_id: bot.id, team_id, app_id }).await?;

        let created = queries::get_app(&self.db, app.id).await?;
        self.set_icon(&created, &bot.avatar).await
    }

    async fn create_from(&self, app: &App, manifest: &Manifest) -> Result<AppCreation> {
        let token = self.workspaces.config_token(app.workspace_id).await?;
        Ok(self.api.create_app(&token, manifest).await?)
    }

    async fn update(&self, app: &App, bot: &Bot) -> Result {
        let Some(app_id) = app.app_id.as_ref().filter(|_| self.setup.configured()) else {
            return Ok(());
        };

        let manifest = Manifest::build(bot, &self.setup)?;
        let digest = manifest.digest();

        if app.manifest_digest.as_ref() == Some(&digest) {
            return Ok(());
        }

        let updating = async {
            let token = self.workspaces.config_token(app.workspace_id).await?;
            Ok(self.api.update_app(&token, app_id, &manifest).await?)
        };
        let Some(update) = tolerate(app_id, "update", updating).await? else {
            return Ok(());
        };
        let status = match update.permissions_updated {
            false => app.status,
            true if app.status.usable() => SlackAppStatus::Outdated,
            true => SlackAppStatus::Created,
        };

        queries::update_app_manifest(&self.db, app.id, &digest, status).await
    }

    async fn set_icon(&self, app: &App, avatar: &BotAvatar) -> Result {
        let Some(app_id) = app.app_id.as_ref().filter(|_| self.setup.configured()) else {
            return Ok(());
        };

        let digest = avatars::digest(avatar);

        if app.icon_digest.as_ref() == Some(&digest) {
            return Ok(());
        }

        let image = avatars::render(avatar, ICON_SIZE).await?;
        let updating = async {
            let token = self.workspaces.config_token(app.workspace_id).await?;
            Ok(self.api.set_icon(&token, app_id, &image).await?)
        };

        if tolerate(app_id, "icon update", updating).await?.is_some() {
            queries::update_app_icon(&self.db, app.id, &digest).await?;
        }

        Ok(())
    }

    async fn delete(&self, app: App) -> Result<bool> {
        let refusal = self.delete_remote(&app).await?;
        let App { id, bot_id, team_id, app_id, .. } = app;

        if let (Some(reason), Some(app_id)) = (refusal, &app_id) {
            warn!(app_id, reason, "slack app deletion failed");
            queries::update_app_kept(&self.db, id, &format!("Slack didn't delete the app: {reason}")).await?;

            let failed = SlackAppDeletionFailed { bot_id, team_id, app_id: app_id.clone(), reason };
            self.events.emit(failed).await?;
            return Ok(false);
        }

        queries::delete_app(&self.db, id).await?;
        self.events.emit(SlackAppDeleted { bot_id, team_id, app_id }).await?;
        Ok(true)
    }

    async fn delete_remote(&self, app: &App) -> Result<Option<String>> {
        let Some(app_id) = &app.app_id else {
            return Ok(None);
        };

        let deleting = async {
            self.setup.require()?;
            let token = self.workspaces.config_token(app.workspace_id).await?;
            Ok(self.api.delete_app(&token, app_id).await?)
        };
        let deleted: Result = deleting.await;

        match deleted {
            Err(error) if error.is::<SlackApiError>() || error.is::<SlackError>() => {
                Ok(Some(error.to_string()))
            }
            deleted => deleted.map(|()| None),
        }
    }

    fn outcome(&self, app: &App, bot: &Bot) -> Result<Option<String>> {
        let name = &bot.display_name;

        Ok(match (app.status, self.install_url(app)?) {
            (SlackAppStatus::Failed, _) => {
                let reason = app.failure_reason.as_deref().unwrap_or("Slack gave no reason");
                Some(format!("I couldn't create {name}'s Slack app: {reason}"))
            }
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

    fn describe(&self, app: &App) -> Result<SlackAppDetail> {
        Ok(SlackAppDetail {
            team_id: app.team_id.clone(),
            status: app.status,
            failure_reason: app.failure_reason.clone(),
            app_id: app.app_id.clone(),
            bot_user_id: app.bot_user_id.clone(),
            install_url: self.install_url(app)?,
            updated_at: app.updated_at,
        })
    }

    fn install_url(&self, app: &App) -> Result<Option<String>> {
        let installable = app.status.installable() && self.setup.configured();

        let Some(client_id) = app.client_id.as_ref().filter(|_| installable) else {
            return Ok(None);
        };

        let query = [
            ("client_id", client_id),
            ("scope", &BOT_SCOPES.join(",")),
            ("redirect_uri", &self.setup.url(CALLBACK_PATH)?),
            ("state", &self.seal.seal(&app.id.simple().to_string())?),
            ("team", &app.team_id),
        ];
        Ok(Some(Url::parse_with_params(AUTHORIZE_URL, query)?.into()))
    }

    fn read_state(&self, state: &str) -> Result<Uuid> {
        let opened = self.seal.open_within(state, INSTALL_LINK_LIFETIME).ok();
        let id = opened.and_then(|id| id.parse().ok());
        Ok(id.ok_or_else(|| SlackError::install("the install link is invalid or has expired"))?)
    }
}

async fn tolerate<T>(app_id: &str, step: &str, work: impl Future<Output = Result<T>>) -> Result<Option<T>> {
    match work.await {
        Err(error) if error.is::<SlackApiError>() => {
            warn!(app_id, step, %error, "slack app management failed");
            Ok(None)
        }
        done => done.map(Some),
    }
}
