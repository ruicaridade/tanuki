use tanuki::http::{CurrentUser, Json, OpenApiRouter, Path, Query, StatusCode, UsableBot, routes};
use tanuki::prelude::*;

use crate::models::ChatThread;
use crate::schema::{
    ChatMessageCreate, MessageFilter, ThreadDetail, ThreadFilter, ThreadListItem, ThreadPatch,
};
use crate::service::ChatService;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(count_settled))
        .routes(routes!(list_threads))
        .routes(routes!(send_message))
        .routes(routes!(read_thread, update_thread))
        .routes(routes!(stop_thread))
}

#[utoipa::path(get, path = "/threads/settled-count", tag = "chat", responses((status = OK, body = i64)))]
async fn count_settled(user: CurrentUser, chat: Dep<ChatService>) -> Result<Json<i64>> {
    Ok(Json(chat.count_settled(&user).await?))
}

#[utoipa::path(
    get,
    path = "/threads",
    tag = "chat",
    params(ThreadFilter),
    responses((status = OK, body = Vec<ThreadListItem>))
)]
async fn list_threads(
    user: CurrentUser,
    chat: Dep<ChatService>,
    Query(filter): Query<ThreadFilter>,
) -> Result<Json<Vec<ThreadListItem>>> {
    let threads = chat.list(&user, &filter).await?;
    Ok(Json(threads.into_iter().map(ChatThread::list_item).collect()))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/threads/{thread_id}",
    tag = "chat",
    params(("name" = String, Path), ("thread_id" = Uuid, Path), MessageFilter),
    responses((status = OK, body = ThreadDetail))
)]
async fn read_thread(
    user: CurrentUser,
    bot: UsableBot,
    chat: Dep<ChatService>,
    Path((_name, thread_id)): Path<(String, Uuid)>,
    Query(filter): Query<MessageFilter>,
) -> Result<Json<ThreadDetail>> {
    Ok(Json(chat.read(&user, &bot, thread_id, filter.before).await?))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/threads",
    tag = "chat",
    params(("name" = String, Path)),
    request_body = ChatMessageCreate,
    responses((status = ACCEPTED, body = ThreadListItem))
)]
async fn send_message(
    user: CurrentUser,
    bot: UsableBot,
    db: Db,
    chat: Dep<ChatService>,
    Json(message): Json<ChatMessageCreate>,
) -> Result<(StatusCode, Json<ThreadListItem>)> {
    let thread = chat.send(&user, &bot, message).await?;
    db.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(thread.list_item())))
}

#[utoipa::path(
    patch,
    path = "/bots/{name}/threads/{thread_id}",
    tag = "chat",
    params(("name" = String, Path), ("thread_id" = Uuid, Path)),
    request_body = ThreadPatch,
    responses((status = OK, body = ThreadListItem))
)]
async fn update_thread(
    user: CurrentUser,
    bot: UsableBot,
    db: Db,
    chat: Dep<ChatService>,
    Path((_name, thread_id)): Path<(String, Uuid)>,
    Json(changes): Json<ThreadPatch>,
) -> Result<Json<ThreadListItem>> {
    let thread = chat.patch(&user, &bot, thread_id, changes).await?;
    db.commit().await?;
    Ok(Json(thread.list_item()))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/threads/{thread_id}/stop",
    tag = "chat",
    params(("name" = String, Path), ("thread_id" = Uuid, Path)),
    responses((status = OK, body = ThreadListItem))
)]
async fn stop_thread(
    user: CurrentUser,
    bot: UsableBot,
    db: Db,
    chat: Dep<ChatService>,
    Path((_name, thread_id)): Path<(String, Uuid)>,
) -> Result<Json<ThreadListItem>> {
    let thread = chat.stop(&user, &bot, thread_id).await?;
    db.commit().await?;
    Ok(Json(thread.list_item()))
}
