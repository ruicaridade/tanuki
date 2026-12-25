use axum::extract::ws::WebSocketUpgrade;
use axum::response::Response;
use tanuki::http::{CurrentUser, Json, OpenApiRouter, OwnedBot, Path, Query, routes};
use tanuki::prelude::*;
use tanuki::protocol::LARGEST_BROWSER_MESSAGE;

use crate::browser::control::ControlService;
use crate::browser::relay::Relay;
use crate::browser::schema::{BrowserDetail, TicketDetail, TicketUse};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(read_browser))
        .routes(routes!(create_ticket))
        .routes(routes!(view_browser))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/browser",
    tag = "computers",
    params(("name" = String, Path)),
    responses((status = OK, body = BrowserDetail))
)]
async fn read_browser(bot: OwnedBot, control: Dep<ControlService>, db: Db) -> Result<Json<BrowserDetail>> {
    let detail = control.describe(&bot).await?;
    db.commit().await?;
    Ok(Json(detail))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/browser/tickets",
    tag = "computers",
    params(("name" = String, Path)),
    responses((status = OK, body = TicketDetail))
)]
async fn create_ticket(
    bot: OwnedBot,
    CurrentUser(user): CurrentUser,
    control: Dep<ControlService>,
    db: Db,
) -> Result<Json<TicketDetail>> {
    let ticket = control.invite(&bot, &user).await?;
    db.commit().await?;
    Ok(Json(TicketDetail { ticket }))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/browser/view",
    tag = "computers",
    params(("name" = String, Path), ("ticket" = String, Query)),
    responses((status = SWITCHING_PROTOCOLS))
)]
async fn view_browser(
    Path(name): Path<String>,
    Query(offered): Query<TicketUse>,
    control: Dep<ControlService>,
    context: Dep<Context>,
    db: Db,
    upgrade: WebSocketUpgrade,
) -> Result<Response> {
    let admitted = control.admit(&name, &offered.ticket).await;
    db.commit().await?;
    let relay = Relay::new(context.into_inner(), admitted?);

    Ok(upgrade
        .max_message_size(LARGEST_BROWSER_MESSAGE)
        .max_frame_size(LARGEST_BROWSER_MESSAGE)
        .on_upgrade(async move |socket| relay.run(socket).await))
}
