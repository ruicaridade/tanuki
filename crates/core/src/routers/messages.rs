use tanuki::Result;
use tanuki::db::Db;
use tanuki::http::{CurrentUser, Json, Path, Router, StatusCode, UsableBot, get, post};
use tanuki::schema::bot::{BotMessageCreate, BotMessageDetail};
use tanuki::scope::Dep;
use tanuki::services::BotConversation;
use uuid::Uuid;

pub fn router() -> Router {
    Router::new()
        .route("/bots/{name}/messages", post(send_message))
        .route("/bots/{name}/messages/{message_id}", get(read_message))
}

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
