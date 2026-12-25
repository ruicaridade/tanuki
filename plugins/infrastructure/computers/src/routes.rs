use tanuki::http::{AdminUser, CurrentUser, Json, OpenApiRouter, OwnedBot, StatusCode, UsableBot, routes};
use tanuki::prelude::*;

use crate::errors::ComputerError;
use crate::events::{ComputerRestarted, LoginChanged, LoginRequested};
use crate::fleet::Fleet;
use crate::models::LoginAgent;
use crate::overview::Overview;
use crate::queries;
use crate::schema::{ClaudeLoginUpdate, ComputerDetail, FleetDetail};
use crate::service::ComputerService;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(read_fleet))
        .routes(routes!(read_computer))
        .routes(routes!(restart))
        .routes(routes!(reset))
        .routes(routes!(save_claude_login, delete_claude_login))
        .routes(routes!(start_codex_login, delete_codex_login))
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

#[utoipa::path(
    put,
    path = "/bots/{name}/logins/claude",
    tag = "computers",
    params(("name" = String, Path)),
    request_body = ClaudeLoginUpdate,
    responses((status = NO_CONTENT))
)]
async fn save_claude_login(
    bot: OwnedBot,
    CurrentUser(user): CurrentUser,
    fleet: Dep<Fleet>,
    events: EventSink,
    Json(login): Json<ClaudeLoginUpdate>,
) -> Result<StatusCode> {
    let sealed = fleet.seal.seal(login.token.as_str())?;
    queries::save_login(events.db(), bot.id, LoginAgent::Claude, Some(&sealed), None).await?;
    changed(&bot, &user, LoginAgent::Claude, true, &events).await
}

#[utoipa::path(
    delete,
    path = "/bots/{name}/logins/claude",
    tag = "computers",
    params(("name" = String, Path)),
    responses((status = NO_CONTENT))
)]
async fn delete_claude_login(
    bot: OwnedBot,
    CurrentUser(user): CurrentUser,
    events: EventSink,
) -> Result<StatusCode> {
    queries::delete_login(events.db(), bot.id, LoginAgent::Claude).await?;
    changed(&bot, &user, LoginAgent::Claude, false, &events).await
}

#[utoipa::path(
    post,
    path = "/bots/{name}/logins/codex",
    tag = "computers",
    params(("name" = String, Path)),
    responses((status = NO_CONTENT))
)]
async fn start_codex_login(
    bot: OwnedBot,
    CurrentUser(user): CurrentUser,
    events: EventSink,
) -> Result<StatusCode> {
    let current = queries::find_login(events.db(), bot.id, LoginAgent::Codex).await?;
    if current.is_some_and(|login| login.job_id.is_some()) {
        return Err(ComputerError::SigningIn.into());
    }

    let requested = events.emit(LoginRequested { bot_id: bot.id, user_id: user.id }).await?;
    queries::save_login(events.db(), bot.id, LoginAgent::Codex, None, Some(requested.id)).await?;
    events.db().commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    path = "/bots/{name}/logins/codex",
    tag = "computers",
    params(("name" = String, Path)),
    responses((status = NO_CONTENT))
)]
async fn delete_codex_login(
    bot: OwnedBot,
    CurrentUser(user): CurrentUser,
    events: EventSink,
) -> Result<StatusCode> {
    queries::delete_login(events.db(), bot.id, LoginAgent::Codex).await?;
    changed(&bot, &user, LoginAgent::Codex, false, &events).await
}

async fn changed(
    bot: &Bot,
    user: &User,
    agent: LoginAgent,
    signed_in: bool,
    events: &EventSink,
) -> Result<StatusCode> {
    events.emit(LoginChanged { bot_id: bot.id, user_id: user.id, agent, signed_in }).await?;
    events.db().commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
