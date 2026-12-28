use tanuki::http::{AdminUser, CurrentUser, Json, OwnedBot, Router, StatusCode, UsableBot, get, post};
use tanuki::prelude::*;

use crate::browser;
use crate::events::ComputerRestarted;
use crate::overview::Overview;
use crate::schema::{ComputerDetail, FleetDetail};
use crate::service::ComputerService;

pub fn router(browser: bool) -> Router {
    let router = Router::new()
        .route("/", get(read_fleet))
        .route("/bots/{name}", get(read_computer))
        .route("/bots/{name}/restart", post(restart))
        .route("/bots/{name}/reset", post(reset));

    if browser { router.merge(browser::routes::router()) } else { router }
}

async fn read_fleet(_user: AdminUser, overview: Dep<Overview>) -> Result<Json<FleetDetail>> {
    Ok(Json(overview.fleet().await?))
}

async fn read_computer(
    bot: UsableBot,
    CurrentUser(user): CurrentUser,
    overview: Dep<Overview>,
) -> Result<Json<ComputerDetail>> {
    Ok(Json(overview.computer(&bot, &user).await?))
}

async fn restart(
    bot: OwnedBot,
    CurrentUser(user): CurrentUser,
    computers: Dep<ComputerService>,
    events: EventSink,
) -> Result<StatusCode> {
    stop(&bot, &user, &computers, &events, false).await
}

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
