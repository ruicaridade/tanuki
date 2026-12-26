use tanuki::http::{AdminUser, CurrentUser, Json, OpenApiRouter, OwnedBot, StatusCode, UsableBot, routes};
use tanuki::prelude::*;

use crate::browser;
use crate::events::ComputerRestarted;
use crate::overview::Overview;
use crate::schema::{ComputerDetail, FleetDetail};
use crate::service::ComputerService;

pub fn router(browser: bool) -> OpenApiRouter {
    let router = OpenApiRouter::new()
        .routes(routes!(read_fleet))
        .routes(routes!(read_computer))
        .routes(routes!(restart))
        .routes(routes!(reset));

    if browser { router.merge(browser::routes::router()) } else { router }
}

#[utoipa::path(get, path = "/", tag = "computers", responses((status = OK, body = FleetDetail)))]
async fn read_fleet(_user: AdminUser, overview: Dep<Overview>) -> Result<Json<FleetDetail>> {
    Ok(Json(overview.fleet().await?))
}

#[utoipa::path(
    get,
    path = "/bots/{name}",
    tag = "computers",
    params(("name" = String, Path)),
    responses((status = OK, body = ComputerDetail))
)]
async fn read_computer(
    bot: UsableBot,
    CurrentUser(user): CurrentUser,
    overview: Dep<Overview>,
) -> Result<Json<ComputerDetail>> {
    Ok(Json(overview.computer(&bot, &user).await?))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/restart",
    tag = "computers",
    params(("name" = String, Path)),
    responses((status = NO_CONTENT))
)]
async fn restart(
    bot: OwnedBot,
    CurrentUser(user): CurrentUser,
    computers: Dep<ComputerService>,
    events: EventSink,
) -> Result<StatusCode> {
    stop(&bot, &user, &computers, &events, false).await
}

#[utoipa::path(
    post,
    path = "/bots/{name}/reset",
    tag = "computers",
    params(("name" = String, Path)),
    responses((status = NO_CONTENT))
)]
async fn reset(
    bot: OwnedBot,
    CurrentUser(user): CurrentUser,
    computers: Dep<ComputerService>,
    events: EventSink,
) -> Result<StatusCode> {
    stop(&bot, &user, &computers, &events, true).await
}

async fn stop(
    bot: &Bot,
    user: &User,
    computers: &ComputerService,
    events: &EventSink,
    erased: bool,
) -> Result<StatusCode> {
    computers.restart(bot.id, erased).await?;
    events.emit(ComputerRestarted { bot_id: bot.id, user_id: user.id, erased }).await?;
    events.db().commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
