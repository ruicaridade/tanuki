use chrono::Duration;
use secrecy::{ExposeSecret, SecretString};
use serde_json::json;
use tanuki::http::StatusCode;
use tanuki::prelude::*;
use tanuki::schema::connection::{BotConnectionUpdate, ConnectionCreate, ConnectionName};
use tanuki::schema::{Invalid, JsonObject};
use tanuki::secrets::SecretSeal;
use tanuki::services::{Bots, Connections};
use url::Url;

use crate::client::{CreatedApp, GithubApi};
use crate::errors::{GithubError, SetupError};
use crate::schema::{ManifestCode, Owner};
use crate::settings::GithubSettings;
use crate::{NAME, PROMPTS, queries};

const LIFETIME: Duration = Duration::hours(1);
const APP_NAME: usize = 34;
const APP_DESCRIPTION: usize = 500;

#[schema]
struct SetupState {
    id: Uuid,
    bot_id: Uuid,
    owner: Owner,
    user_id: Uuid,
}

#[derive(Service)]
pub struct SetupService {
    db: Db,
    api: Dep<GithubApi>,
    bots: Dep<dyn Bots>,
    connections: Dep<dyn Connections>,
    context: Dep<Context>,
    settings: Dep<GithubSettings>,
}

impl SetupService {
    pub async fn start(&self, bot: &Bot, owner: Owner, personal: bool, user_id: Uuid) -> Result<String> {
        let seal = self.seal();
        let public_url = self.context.settings.public_url.as_ref().filter(|_| seal.available());
        let public_url = public_url.ok_or(SetupError::Unavailable)?.as_str().trim_end_matches('/');

        self.require_unconnected(bot).await?;

        let name: String = bot.display_name.chars().take(APP_NAME).collect();
        let description = format!("{}, a Tanuki bot. {}", bot.display_name, bot.description);
        let manifest = json!({
            "name": name,
            "url": public_url,
            "description": description.chars().take(APP_DESCRIPTION).collect::<String>(),
            "hook_attributes": { "url": format!("{public_url}/events/github"), "active": false },
            "redirect_url": format!("{public_url}/plugins/github/apps/callback"),
            "public": false,
            "default_permissions": {
                "contents": "write",
                "pull_requests": "write",
                "issues": "write",
                "checks": "read",
                "actions": "read",
                "statuses": "read",
                "metadata": "read",
            },
            "default_events": [],
        });
        let state = SetupState { id: Uuid::now_v7(), bot_id: bot.id, owner: owner.clone(), user_id };
        queries::update_setup(&self.db, bot.id, state.id).await?;

        let state = seal.seal(&serde_json::to_string(&state)?)?;

        PROMPTS.render(
            "setup.html",
            json!({
                "name": name,
                "owner": owner,
                "form_url": self.form_url(&owner, personal, &state)?,
                "manifest": manifest.to_string(),
            }),
        )
    }

    pub async fn finish(&self, state: &str, code: &ManifestCode) -> Result<String> {
        let setup = self.read_state(state)?;
        self.connections.require_admin(Some(setup.user_id)).await?;

        if !queries::delete_setup(&self.db, setup.bot_id, setup.id).await? {
            return Err(
                SetupError::failed("this setup was already finished or replaced by a newer one").into()
            );
        }

        let bot = self.bots.find(setup.bot_id).await?;
        let bot = bot.ok_or_else(|| SetupError::failed("the bot this setup was started for is gone"))?;
        self.require_unconnected(&bot).await?;

        let app = self.api.convert_manifest(code).await.map_err(refused)?;
        let (created, wanted) = (&app.owner.login, &setup.owner);

        if !created.eq_ignore_ascii_case(wanted) {
            let reason = format!(
                "the app was created under '{created}', not '{wanted}'; \
                sign in to GitHub as '{wanted}' and start again"
            );
            return Err(SetupError::failed(reason).into());
        }

        let installation = format!("{}/apps/{}/installations/new", self.settings.web(), app.slug);
        self.connect(&bot, app, setup.user_id).await?;
        Ok(installation)
    }

    async fn connect(&self, bot: &Bot, app: CreatedApp, user_id: Uuid) -> Result {
        let name = connection_name(bot)?;
        let settings = JsonObject::from_iter([
            ("owner".to_owned(), app.owner.login.as_str().into()),
            ("bot_id".to_owned(), bot.id.to_string().into()),
        ]);
        let draft = ConnectionCreate {
            plugin: NAME.parse().map_err(|reason: String| Invalid::new("plugin", reason))?,
            name: name.clone(),
            credential: credential(&app),
            settings,
        };
        let assignment = BotConnectionUpdate { connection: name, settings: JsonObject::new() };
        let conflicted = |error: Error| match error.status() {
            Some(StatusCode::CONFLICT) => SetupError::Conflict { bot: bot.name.clone() }.into(),
            _ => error,
        };

        self.connections.create(draft, Some(user_id)).await.map_err(conflicted)?;
        let connected = self.connections.connect(bot, NAME, assignment, Some(user_id)).await;
        connected.map(drop).map_err(conflicted)
    }

    async fn require_unconnected(&self, bot: &Bot) -> Result {
        let assigned = self.connections.list_for_bot(bot).await?;

        if assigned.iter().any(|assignment| assignment.plugin == NAME) {
            let reason = format!("bot '{}' already has a GitHub connection; remove it first", bot.name);
            return Err(SetupError::failed(reason).into());
        }

        let name = connection_name(bot)?;
        let bot_id = bot.id.to_string();

        for listed in self.connections.list().await?.iter().filter(|listed| listed.plugin == NAME) {
            let found = self.connections.read(NAME, &listed.name).await?;
            let owned = found.settings.get("bot_id").and_then(|id| id.as_str()) == Some(&bot_id);

            if owned || listed.name == *name {
                let reason = format!(
                    "connection '{}' from an earlier setup still exists; assign it to the bot again, \
                    or delete it and its App on GitHub before starting over",
                    listed.name
                );
                return Err(SetupError::failed(reason).into());
            }
        }

        Ok(())
    }

    fn form_url(&self, owner: &Owner, personal: bool, state: &str) -> Result<Url> {
        let path = match personal {
            true => "/settings/apps/new".to_owned(),
            false => format!("/organizations/{owner}/settings/apps/new"),
        };
        Ok(Url::parse_with_params(&format!("{}{path}", self.settings.web()), [("state", state)])?)
    }

    fn read_state(&self, state: &str) -> Result<SetupState> {
        let opened = self.seal().open_within(state, LIFETIME).ok();
        let setup = opened.and_then(|opened| serde_json::from_str(&opened).ok());
        Ok(setup.ok_or_else(|| SetupError::failed("the setup link is invalid or has expired"))?)
    }

    fn seal(&self) -> SecretSeal {
        SecretSeal::new(self.context.settings.secret_key.as_ref())
    }
}

fn connection_name(bot: &Bot) -> Result<ConnectionName> {
    Ok(bot.name.replace('_', "-").parse().map_err(|reason: String| Invalid::new("name", reason))?)
}

fn credential(app: &CreatedApp) -> JsonObject {
    let exposed = |secret: &SecretString| secret.expose_secret().into();
    let fields = [
        ("app_id", Some(app.id.into())),
        ("private_key", Some(exposed(&app.pem))),
        ("slug", Some(app.slug.as_str().into())),
        ("client_id", app.client_id.as_deref().map(Into::into)),
        ("webhook_secret", app.webhook_secret.as_ref().map(exposed)),
        ("client_secret", app.client_secret.as_ref().map(exposed)),
    ];

    fields.into_iter().filter_map(|(name, value)| Some((name.to_owned(), value?))).collect()
}

fn refused(error: GithubError) -> SetupError {
    match error.status() {
        Some(404 | 422) => SetupError::failed(
            "GitHub wouldn't exchange this setup code; it has expired or was already used, \
            so start the setup again",
        ),
        Some(0) => SetupError::Unreachable,
        _ => SetupError::Upstream,
    }
}

#[cfg(test)]
mod tests {
    use axum::routing::post;
    use axum::{Json, Router, serve};
    use rcgen::{KeyPair, PKCS_RSA_SHA256};
    use sqlx::query;
    use tanuki::services::Identities;
    use tanuki_testing::{Database, Tanuki, bot, scope, settings};
    use tokio::net::TcpListener;

    use super::*;
    use crate::Github;

    const ADMIN: &str = "admin@example.org";

    async fn github() -> Github {
        let app = json!({
            "id": 1,
            "slug": "scout",
            "pem": KeyPair::generate_for(&PKCS_RSA_SHA256).unwrap().serialize_pem(),
            "owner": { "login": "acme" },
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let router =
            Router::new().route("/app-manifests/{code}/conversions", post(async move || Json(app.clone())));
        tokio::spawn(async move { serve(listener, router).await.unwrap() });

        Github::new(serde_json::from_value(json!({ "api_url": address })).unwrap())
    }

    fn state(page: &str) -> String {
        let action = page.split("action=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap();
        let action = Url::parse(&action.replace("&#x2f;", "/")).unwrap();
        action.query_pairs().find(|(name, _)| name == "state").unwrap().1.into_owned()
    }

    #[tokio::test]
    async fn a_setup_finishes_once_and_only_when_it_is_the_latest() {
        let database = Database::create().await;
        let github = github().await;
        let tanuki = || {
            let mut settings = settings(&database.url);
            settings.admin_emails = vec![ADMIN.to_owned()];
            settings.secret_key = Some("a setup key that is long enough".into());
            settings.public_url = Some("https://tanuki.example.org".parse().unwrap());
            Tanuki::new(settings).unwrap().plugin(Github::new(github.settings.clone()))
        };
        tanuki().migrate().await.unwrap();
        let running = tanuki().start().await.unwrap();

        let opened = scope(&running);
        let admin = opened.get::<dyn Identities>().await.unwrap().ensure_user(ADMIN).await.unwrap();
        let bot = bot("scout");
        query(
            "INSERT INTO bots (id, name, display_name, description, soul, model_id, tools, config, avatar, builtin)
            VALUES ($1, $2, $2, $3, $4, $5, $6, $7, $8, false)",
        )
        .bind(bot.id)
        .bind(&bot.name)
        .bind(&bot.description)
        .bind(&bot.soul)
        .bind(&bot.model_id)
        .bind(&bot.tools)
        .bind(&bot.config)
        .bind(&bot.avatar)
        .execute(opened.db())
        .await
        .unwrap();

        let setups = opened.get::<SetupService>().await.unwrap();
        let begin = async || {
            let page = setups.start(&bot, "acme".parse().unwrap(), false, admin.id).await.unwrap();
            state(&page)
        };
        let finish = async |state: &str| setups.finish(state, &"code".parse().unwrap()).await;
        let (replaced, latest) = (begin().await, begin().await);

        assert!(finish(&replaced).await.unwrap_err().to_string().contains("replaced"));
        assert!(finish(&latest).await.unwrap().ends_with("/apps/scout/installations/new"));
        assert!(finish(&latest).await.unwrap_err().to_string().contains("already finished"));
    }
}
