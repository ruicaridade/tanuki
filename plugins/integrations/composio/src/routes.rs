use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use serde_json::json;
use tanuki_plugin::protocol::{PluginBot, PluginConnection, PluginEvent, PluginUser, WebAnswer, WebRequest};
use tanuki_plugin::{Core, Refusal, Result};

use crate::apps::list_apps;
use crate::catalog::{self, AppSlug};
use crate::client::{ComposioApi, ComposioServer};
use crate::connection::ComposioCredential;
use crate::errors::ComposioError;
use crate::rules::Rules;
use crate::schema::{BotAppsDetail, SignInLink};

const APPS: &str = "/bots/{name}/apps";
const LINKS: &str = "/bots/{name}/apps/{app}/links";
const LINK_OPENED: &str = "composio.sign_in_link.opened";
const ADMIN_REQUIRED: &str = "only a Tanuki admin can do this";

pub async fn answer(server: &ComposioServer, request: WebRequest) -> Result<WebAnswer> {
    let (Some(user), Some(bot)) = (&request.user, &request.bot) else {
        return Err(Refusal::refused("this request names no person and bot"));
    };
    let core = Core::from(request.core.clone());

    match (request.method.as_str(), request.route.as_deref()) {
        ("GET", Some(APPS)) => show_apps(server, core, user, bot).await,
        ("POST", Some(LINKS)) => {
            let app = request.parameters.get("app").cloned().unwrap_or_default();
            create_link(server, core, user, bot, app).await
        }
        _ => Err(Refusal::refused("this plugin has no such route")),
    }
}

async fn show_apps(
    server: &ComposioServer,
    core: Core,
    user: &PluginUser,
    bot: &PluginBot,
) -> Result<WebAnswer> {
    let Some(connection) = core.bot_connection(bot.id).await? else {
        return refuse(ComposioError::NotAssigned { bot: bot.name.clone() });
    };
    let api = open(server, &connection)?;
    let rules = Rules::new(core, bot.id).apps().await?;

    let apps = list_apps(&api, rules).await;
    let (mut suggested, problem) = match api.suggested_apps().await {
        Ok(suggested) => (suggested, None),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };
    suggested.retain(|app| !catalog::is_blocked(app) && apps.iter().all(|found| found.rules.app != *app));

    json_answer(200, &BotAppsDetail { apps, suggested, problem, may_connect: user.admin })
}

async fn create_link(
    server: &ComposioServer,
    core: Core,
    user: &PluginUser,
    bot: &PluginBot,
    app: String,
) -> Result<WebAnswer> {
    if !user.admin {
        return json_answer(403, &json!({ "detail": ADMIN_REQUIRED }));
    }

    let app: AppSlug = match app.parse() {
        Ok(app) => app,
        Err(reason) => return json_answer(422, &json!({ "detail": format!("Invalid URL: {reason}") })),
    };

    if catalog::is_blocked(&app) {
        return refuse(ComposioError::BlockedApp { app });
    }

    let Some(connection) = core.bot_connection(bot.id).await? else {
        return refuse(ComposioError::NotAssigned { bot: bot.name.clone() });
    };
    let api = open(server, &connection)?;
    let opened = json!({
        "bot_id": bot.id,
        "connection_id": connection.id,
        "user_id": user.id,
        "app": app,
    });
    let opened = PluginEvent {
        event_type: LINK_OPENED.to_owned(),
        data: opened.as_object().cloned().unwrap_or_default(),
        ..PluginEvent::default()
    };
    core.emit(vec![opened]).await?;

    match api.sign_in_link(&app).await {
        Ok(link) => json_answer(200, &SignInLink { url: link.into() }),
        Err(error) => refuse(error),
    }
}

fn open(server: &ComposioServer, connection: &PluginConnection) -> Result<ComposioApi> {
    Ok(server.open(ComposioCredential::read(connection)?))
}

fn refuse(error: ComposioError) -> Result<WebAnswer> {
    match error.status() {
        Some(status) => json_answer(status, &json!({ "detail": error.to_string() })),
        None => Err(error.into()),
    }
}

fn json_answer(status: u16, body: &impl Serialize) -> Result<WebAnswer> {
    let body = serde_json::to_vec(body).map_err(Refusal::permanent)?;

    Ok(WebAnswer {
        status,
        headers: vec![("content-type".to_owned(), "application/json".to_owned())],
        body_base64: STANDARD.encode(body),
        events: Vec::new(),
    })
}
