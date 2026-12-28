use tanuki::http::{CurrentUser, Json, Path, Query, Router, StatusCode, UsableBot, get, post};
use tanuki::prelude::*;

use crate::models::ChatThread;
use crate::schema::{
    ChatMessageCreate, PreviousPage, PreviousThreadListItem, ThreadDetail, ThreadPage, ThreadPlace,
    ThreadSummary,
};
use crate::service::ChatService;

pub fn router() -> Router {
    Router::new()
        .route("/bots/{name}/thread", get(read_thread).post(send_message))
        .route("/bots/{name}/thread/stop", post(stop_thread))
        .route("/bots/{name}/thread/fresh", post(start_fresh))
        .route("/bots/{name}/previous-threads", get(list_previous_threads))
        .route("/bots/{name}/previous-threads/{thread_id}", get(read_previous_thread))
}

async fn read_thread(
    user: CurrentUser,
    bot: UsableBot,
    chat: Dep<ChatService>,
    Query(page): Query<ThreadPage>,
) -> Result<Json<ThreadDetail>> {
    let place = ThreadPlace { audience: page.audience, team: page.team };
    Ok(Json(chat.read(&user, &bot, place, page.before).await?))
}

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

async fn list_previous_threads(
    user: CurrentUser,
    bot: UsableBot,
    chat: Dep<ChatService>,
    Query(page): Query<PreviousPage>,
) -> Result<Json<Vec<PreviousThreadListItem>>> {
    let threads = chat.list_previous(&user, &bot, page.before).await?;
    Ok(Json(threads.into_iter().map(ChatThread::previous).collect()))
}

async fn read_previous_thread(
    user: CurrentUser,
    bot: UsableBot,
    chat: Dep<ChatService>,
    Path((_name, thread_id)): Path<(String, Uuid)>,
    Query(page): Query<PreviousPage>,
) -> Result<Json<ThreadDetail>> {
    Ok(Json(chat.read_previous(&user, &bot, thread_id, page.before).await?))
}
