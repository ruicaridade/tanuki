use tanuki::http::{CurrentUser, Json, OpenApiRouter, Path, Query, StatusCode, UsableBot, routes};
use tanuki::prelude::*;

use crate::models::ChatThread;
use crate::schema::{
    ChatMessageCreate, PreviousPage, PreviousThreadListItem, ThreadDetail, ThreadPage, ThreadPlace,
    ThreadSummary,
};
use crate::service::ChatService;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(read_thread, send_message))
        .routes(routes!(stop_thread))
        .routes(routes!(start_fresh))
        .routes(routes!(list_previous_threads))
        .routes(routes!(read_previous_thread))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/thread",
    tag = "chat",
    params(("name" = String, Path), ThreadPage),
    responses((status = OK, body = ThreadDetail))
)]
async fn read_thread(
    user: CurrentUser,
    bot: UsableBot,
    chat: Dep<ChatService>,
    Query(page): Query<ThreadPage>,
) -> Result<Json<ThreadDetail>> {
    let place = ThreadPlace { audience: page.audience, team: page.team };
    Ok(Json(chat.read(&user, &bot, place, page.before).await?))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/thread",
    tag = "chat",
    params(("name" = String, Path), ThreadPlace),
    request_body = ChatMessageCreate,
    responses((status = ACCEPTED, body = ThreadSummary))
)]
async fn send_message(
    user: CurrentUser,
    bot: UsableBot,
    db: Db,
    chat: Dep<ChatService>,
    Query(place): Query<ThreadPlace>,
    Json(message): Json<ChatMessageCreate>,
) -> Result<(StatusCode, Json<ThreadSummary>)> {
    let thread = chat.send(&user, &bot, place, &message.text).await?;
    db.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(thread.summary())))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/thread/stop",
    tag = "chat",
    params(("name" = String, Path), ThreadPlace),
    responses((status = OK, body = ThreadSummary))
)]
async fn stop_thread(
    user: CurrentUser,
    bot: UsableBot,
    db: Db,
    chat: Dep<ChatService>,
    Query(place): Query<ThreadPlace>,
) -> Result<Json<ThreadSummary>> {
    let thread = chat.stop(&user, &bot, place).await?;
    db.commit().await?;
    Ok(Json(thread.summary()))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/thread/fresh",
    tag = "chat",
    params(("name" = String, Path), ThreadPlace),
    responses((status = OK, body = ThreadSummary))
)]
async fn start_fresh(
    user: CurrentUser,
    bot: UsableBot,
    db: Db,
    chat: Dep<ChatService>,
    Query(place): Query<ThreadPlace>,
) -> Result<Json<ThreadSummary>> {
    let thread = chat.start_fresh(&user, &bot, place).await?;
    db.commit().await?;
    Ok(Json(thread.summary()))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/previous-threads",
    tag = "chat",
    params(("name" = String, Path), PreviousPage),
    responses((status = OK, body = Vec<PreviousThreadListItem>))
)]
async fn list_previous_threads(
    user: CurrentUser,
    bot: UsableBot,
    chat: Dep<ChatService>,
    Query(page): Query<PreviousPage>,
) -> Result<Json<Vec<PreviousThreadListItem>>> {
    let threads = chat.list_previous(&user, &bot, page.before).await?;
    Ok(Json(threads.into_iter().map(ChatThread::previous).collect()))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/previous-threads/{thread_id}",
    tag = "chat",
    params(("name" = String, Path), ("thread_id" = Uuid, Path), PreviousPage),
    responses((status = OK, body = ThreadDetail))
)]
async fn read_previous_thread(
    user: CurrentUser,
    bot: UsableBot,
    chat: Dep<ChatService>,
    Path((_name, thread_id)): Path<(String, Uuid)>,
    Query(page): Query<PreviousPage>,
) -> Result<Json<ThreadDetail>> {
    Ok(Json(chat.read_previous(&user, &bot, thread_id, page.before).await?))
}
