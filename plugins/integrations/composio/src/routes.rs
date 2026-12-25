use tanuki::http::{AdminUser, CurrentUser, ErrorDetail, Json, OpenApiRouter, OwnedBot, Path, routes};
use tanuki::prelude::*;
use tanuki::services::{ConnectionResolver, Connections};

use crate::apps::list_apps;
use crate::catalog::{self, AppSlug};
use crate::client::ComposioServer;
use crate::errors::ComposioError;
use crate::events::SignInLinkOpened;
use crate::rules::Rules;
use crate::schema::{BotAppsDetail, SignInLink};
use crate::{Composio, NAME};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(apps)).routes(routes!(create_link))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/apps",
    tag = "composio",
    params(("name" = String, Path)),
    responses(
        (status = OK, body = BotAppsDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = BAD_GATEWAY, body = ErrorDetail),
    )
)]
async fn apps(
    bot: OwnedBot,
    user: CurrentUser,
    db: Db,
    resolver: Dep<dyn ConnectionResolver>,
    connections: Dep<dyn Connections>,
    server: Dep<ComposioServer>,
) -> Result<Json<BotAppsDetail>> {
    let connection = open_connection(&bot, &*resolver).await?;
    let rules = Rules::read(&db, bot.id).await?;
    let may_connect = connections.is_admin(Some(user.id)).await?;
    db.commit().await?;

    let api = server.open(connection.credential);
    let apps = list_apps(&api, rules.apps()).await;
    let (mut suggested, problem) = match api.suggested_apps().await {
        Ok(suggested) => (suggested, None),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };
    suggested.retain(|app| !catalog::is_blocked(app) && apps.iter().all(|found| found.rules.app != *app));

    Ok(Json(BotAppsDetail { apps, suggested, problem, may_connect }))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/apps/{app}/links",
    tag = "composio",
    params(("name" = String, Path), ("app" = String, Path)),
    responses(
        (status = OK, body = SignInLink),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = BAD_GATEWAY, body = ErrorDetail),
    )
)]
async fn create_link(
    admin: AdminUser,
    bot: OwnedBot,
    Path((_name, app)): Path<(String, AppSlug)>,
    db: Db,
    events: EventSink,
    resolver: Dep<dyn ConnectionResolver>,
    server: Dep<ComposioServer>,
) -> Result<Json<SignInLink>> {
    if catalog::is_blocked(&app) {
        return Err(ComposioError::BlockedApp { app }.into());
    }

    let connection = open_connection(&bot, &*resolver).await?;
    let requested = SignInLinkOpened {
        bot_id: bot.id,
        connection_id: connection.id,
        user_id: admin.id,
        app: app.clone(),
    };
    events.emit(requested).await?;
    db.commit().await?;

    let link = server.open(connection.credential).sign_in_link(&app).await?;
    Ok(Json(SignInLink { url: link.into() }))
}

async fn open_connection(bot: &Bot, resolver: &dyn ConnectionResolver) -> Result<ActiveConnection<Composio>> {
    let assigned = resolver.unsealed(bot).await?.remove(NAME);
    let assigned = assigned.ok_or_else(|| ComposioError::NotAssigned { bot: bot.name.clone() })?;
    ActiveConnection::read(assigned)
}
