use tanuki::Result;
use tanuki::db::Db;
use tanuki::http::{CurrentUser, ErrorDetail, Json, OpenApiRouter, Path, StatusCode, UsableBot, routes};
use tanuki::schema::bot::{BotMessageCreate, BotMessageDetail};
use tanuki::scope::Dep;
use tanuki::services::BotConversation;
use uuid::Uuid;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(send_message)).routes(routes!(read_message))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/messages",
    tag = "bots",
    params(("name" = String, Path)),
    request_body = BotMessageCreate,
    responses(
        (status = ACCEPTED, body = BotMessageDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn send_message(
    bot: UsableBot,
    user: CurrentUser,
    conversation: Dep<dyn BotConversation>,
    db: Db,
    Json(message): Json<BotMessageCreate>,
) -> Result<(StatusCode, Json<BotMessageDetail>)> {
    let accepted = conversation.send_message(&bot, message, &user).await?;
    db.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(accepted)))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/messages/{message_id}",
    tag = "bots",
    params(("name" = String, Path), ("message_id" = Uuid, Path)),
    responses(
        (status = OK, body = BotMessageDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn read_message(
    bot: UsableBot,
    user: CurrentUser,
    conversation: Dep<dyn BotConversation>,
    db: Db,
    Path((_name, message_id)): Path<(String, Uuid)>,
) -> Result<Json<BotMessageDetail>> {
    let found = conversation.read_message(&bot, message_id, &user).await?;
    db.commit().await?;
    Ok(Json(found))
}
