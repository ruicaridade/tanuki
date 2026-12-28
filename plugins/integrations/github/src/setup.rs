use chrono::{DateTime, TimeDelta, Utc};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use tanuki_plugin::protocol::PluginBot;
use tanuki_plugin::{Core, NewConnection, Refusal, render};
use url::Url;
use uuid::Uuid;

use crate::client::{CreatedApp, GithubApi};
use crate::errors::{GithubError, SetupError};
use crate::queries;
use crate::schema::{JsonObject, ManifestCode, Owner};
use crate::settings::GithubSettings;

const LIFETIME: TimeDelta = TimeDelta::hours(1);
const APP_NAME: usize = 34;
const APP_DESCRIPTION: usize = 500;
const PAGE: &str = include_str!("../prompts/setup.html");

type Answer<T = ()> = Result<T, SetupError>;

#[derive(Deserialize)]
struct DescribedBot {
    description: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SetupState {
    id: Uuid,
    bot_id: Uuid,
    owner: Owner,
    user_id: Uuid,
}

impl SetupState {
    fn is_fresh(&self) -> bool {
        let started = self.id.get_timestamp().and_then(|started| {
            let (seconds, nanoseconds) = started.to_unix();
            DateTime::from_timestamp(seconds.try_into().ok()?, nanoseconds)
        });
        started.is_some_and(|started| Utc::now() - started <= LIFETIME)
    }
}

pub struct SetupService<'a> {
    pub core: Core,
    pub db: PgPool,
    pub api: &'a GithubApi,
    pub settings: &'a GithubSettings,
}

impl SetupService<'_> {
    pub async fn start(&self, name: &str, owner: Owner, personal: bool, user_id: Uuid) -> Answer<String> {
        let bots = self.core.list_bots(None).await?;
        let bot = bots.into_iter().find(|bot| bot.name == name);
        let missing = || SetupError::BotMissing { name: name.to_owned() };
        let bot = bot.ok_or_else(missing)?;

        let public_url = self.core.public_url().trim_end_matches('/');
        let state = SetupState { id: Uuid::now_v7(), bot_id: bot.id, owner: owner.clone(), user_id };
        let sealed = self.core.seal(&json!(state).to_string()).await;
        let sealed = sealed.ok().filter(|_| !public_url.is_empty()).ok_or(SetupError::Unavailable)?;

        self.require_unconnected(&bot).await?;

        let app_name: String = bot.display_name.chars().take(APP_NAME).collect();
        let described: Option<DescribedBot> =
            self.core.ask("bots/describe", &json!({ "bot_id": bot.id })).await?;
        let described = described.ok_or_else(missing)?;
        let description = format!("{}, a Tanuki bot. {}", bot.display_name, described.description);
        let manifest = json!({
            "name": app_name,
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
        let page = render(
            PAGE,
            json!({
                "name": app_name,
                "owner": owner,
                "form_url": self.form_url(&owner, personal, &sealed)?,
                "manifest": manifest.to_string(),
            }),
        )?;

        queries::update_setup(&self.db, bot.id, state.id).await.map_err(SetupError::stored)?;
        Ok(page)
    }

    pub async fn finish(&self, state: &str, code: &ManifestCode) -> Answer<String> {
        let setup = self.read_state(state).await?;
        let person = self.core.get_user(setup.user_id).await?;

        if !person.is_some_and(|person| person.admin) {
            return Err(SetupError::AdminRequired);
        }

        let mut claim = self.db.begin().await.map_err(SetupError::stored)?;
        let claimed = queries::delete_setup(&mut *claim, setup.bot_id, setup.id).await;

        if !claimed.map_err(SetupError::stored)? {
            return Err(SetupError::failed("this setup was already finished or replaced by a newer one"));
        }

        let bot = self.core.find_bot(setup.bot_id).await?;
        let bot = bot.ok_or_else(|| SetupError::failed("the bot this setup was started for is gone"))?;
        self.require_unconnected(&bot).await?;

        let app = self.api.convert_manifest(code).await.map_err(refused)?;
        let (created, wanted) = (&app.owner.login, &setup.owner);

        if !created.eq_ignore_ascii_case(wanted) {
            return Err(SetupError::failed(format!(
                "the app was created under '{created}', not '{wanted}'; \
                sign in to GitHub as '{wanted}' and start again"
            )));
        }

        self.connect(&bot, &app, setup.user_id).await?;
        claim.commit().await.map_err(SetupError::stored)?;
        Ok(format!("{}/apps/{}/installations/new", self.settings.web(), app.slug))
    }

    async fn connect(&self, bot: &PluginBot, app: &CreatedApp, user_id: Uuid) -> Answer {
        let connection = NewConnection {
            name: connection_name(bot),
            credential: credential(app),
            settings: JsonObject::from_iter([
                ("owner".to_owned(), app.owner.login.as_str().into()),
                ("bot_id".to_owned(), bot.id.to_string().into()),
            ]),
            bot_id: bot.id,
            bot_settings: JsonObject::new(),
            user_id,
        };

        let created = self.core.create_connection(&connection).await?;
        created.map(drop).ok_or_else(|| SetupError::Conflict { bot: bot.name.clone() })
    }

    async fn require_unconnected(&self, bot: &PluginBot) -> Answer {
        if self.core.bot_connection(bot.id).await?.is_some() {
            let reason = format!("bot '{}' already has a GitHub connection; remove it first", bot.name);
            return Err(SetupError::failed(reason));
        }

        let (name, bot_id) = (connection_name(bot), bot.id.to_string());
        let earlier = self.core.list_connections().await?.into_iter().find(|connection| {
            let owner = connection.settings.get("bot_id").and_then(|id| id.as_str());
            connection.name == name || owner == Some(&bot_id)
        });

        match earlier {
            Some(earlier) => Err(SetupError::failed(format!(
                "connection '{}' from an earlier setup still exists; assign it to the bot again, \
                or delete it and its App on GitHub before starting over",
                earlier.name
            ))),
            None => Ok(()),
        }
    }

    fn form_url(&self, owner: &Owner, personal: bool, state: &str) -> Answer<Url> {
        let path = match personal {
            true => "/settings/apps/new".to_owned(),
            false => format!("/organizations/{owner}/settings/apps/new"),
        };
        let address = format!("{}{path}", self.settings.web());
        let address = Url::parse_with_params(&address, [("state", state)]);
        Ok(address.map_err(Refusal::permanent)?)
    }

    async fn read_state(&self, state: &str) -> Answer<SetupState> {
        let opened = self.core.open(state).await.ok();
        let setup = opened.and_then(|opened| serde_json::from_str(&opened).ok());
        let setup = setup.filter(SetupState::is_fresh);
        setup.ok_or_else(|| SetupError::failed("the setup link is invalid or has expired"))
    }
}

fn connection_name(bot: &PluginBot) -> String {
    bot.name.replace('_', "-")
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
    use axum::http::{StatusCode, header};
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use rcgen::{KeyPair, PKCS_RSA_SHA256};
    use serde_json::Value;
    use tanuki_plugin::protocol::WebAnswer;
    use tanuki_testing::Database;
    use tanuki_testing::program::{Program, StandIn, admin, plugin_bot};
    use tokio::sync::OnceCell;

    use super::*;
    use crate::Github;

    const CREATE_CONNECTION: &str = "plugin-api/connections/create";

    fn text(answer: &WebAnswer) -> String {
        String::from_utf8(STANDARD.decode(&answer.body_base64).unwrap()).unwrap()
    }

    fn state(page: &str) -> String {
        let action = page.split("action=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap();
        let action = Url::parse(&action.replace("&#x2f;", "/")).unwrap();
        action.query_pairs().find(|(name, _)| name == "state").unwrap().1.into_owned()
    }

    #[tokio::test]
    async fn a_setup_finishes_once_and_only_when_it_is_the_latest() {
        let github = StandIn::open().await;
        let app = json!({
            "id": 1,
            "slug": "scout",
            "pem": KeyPair::generate_for(&PKCS_RSA_SHA256).unwrap().serialize_pem(),
            "owner": { "login": "acme" },
        });
        github.answer("app-manifests/code/conversions", app);

        let db = Database::migrated(concat!(env!("CARGO_MANIFEST_DIR"), "/migrations")).await;
        let settings = serde_json::from_value(json!({ "api_url": github.address })).unwrap();
        let plugin = Github { db: OnceCell::from(db), ..Github::new(settings).unwrap() };
        let program = Program::start(plugin).await;

        let (bot, admin) = (plugin_bot("scout"), admin());
        let mut described = json!(bot);
        described["description"] = "A bot made for a test".into();
        for (question, answer) in [
            ("bots/list", json!([bot])),
            ("bots/find", json!(bot)),
            ("bots/describe", described),
            ("users/find", json!(admin)),
            ("connections/of-bot", Value::Null),
            ("connections/list", json!([])),
            ("connections/create", json!(Uuid::now_v7())),
        ] {
            program.core.answer(&format!("plugin-api/{question}"), answer);
        }

        let begin = async || {
            let mut request = program.web_request("GET", "/bots/{name}/app");
            request.parameters = [("name".to_owned(), bot.name.clone())].into();
            request.query = "owner=acme".to_owned();
            request.user = Some(admin.clone());

            let answer = program.request(&request).await;
            assert_eq!(answer.status, StatusCode::OK, "{}", text(&answer));
            state(&text(&answer))
        };
        let finish = async |state: &str| {
            let mut address = Url::parse("https://tanuki.example.org").unwrap();
            address.query_pairs_mut().append_pair("code", "code").append_pair("state", state);

            let mut request = program.web_request("GET", "/apps/callback");
            request.query = address.query().unwrap().to_owned();
            program.request(&request).await
        };
        let (replaced, latest) = (begin().await, begin().await);

        let refused = finish(&replaced).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST);
        assert!(text(&refused).contains("replaced"));
        assert!(github.paths().is_empty());

        let finished = finish(&latest).await;
        assert_eq!(finished.status, StatusCode::SEE_OTHER, "{}", text(&finished));
        let installation = "https://github.com/apps/scout/installations/new".to_owned();
        assert_eq!(finished.headers, [(header::LOCATION.to_string(), installation)]);

        let refused = finish(&latest).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST);
        assert!(text(&refused).contains("already finished"));

        let created = program.core.requests(CREATE_CONNECTION);
        assert_eq!(created.len(), 1);
        assert_eq!(created[0]["bot_id"], json!(bot.id));
        assert_eq!(created[0]["user_id"], json!(admin.id));
        assert_eq!(created[0]["settings"], json!({ "owner": "acme", "bot_id": bot.id }));
    }
}
