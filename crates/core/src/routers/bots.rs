use tanuki::http::{
    CurrentUser, EditableBot, Json, OwnedBot, Path, Router, StatusCode, UsableBot, delete, get, put,
};
use tanuki::prelude::*;
use tanuki::schema::access::{BotGrantCreate, BotGrantListItem, BotOpennessUpdate};
use tanuki::schema::bot::{BotCreate, BotDetail, BotListItem, BotPatch};
use tanuki::schema::identity::UserEmail;
use tanuki::services::{Access, Bots};

pub fn router() -> Router {
    Router::new()
        .route("/bots", get(list_bots).post(create_bot))
        .route("/bots/{name}", get(read_bot).patch(update_bot).delete(delete_bot))
        .route("/bots/{name}/grants", get(list_grants).put(put_grant))
        .route("/bots/{name}/grants/{email}", delete(delete_grant))
        .route("/bots/{name}/openness", put(update_openness))
}

async fn list_bots(
    user: CurrentUser,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    db: Db,
) -> Result<Json<Vec<BotListItem>>> {
    let allowed = access.accessible(bots.list().await?, Some(user.id)).await?;
    db.commit().await?;
    Ok(Json(allowed.iter().map(Bot::list_item).collect()))
}

async fn create_bot(
    user: CurrentUser,
    bots: Dep<dyn Bots>,
    db: Db,
    Json(draft): Json<BotCreate>,
) -> Result<(StatusCode, Json<BotDetail>)> {
    let bot = bots.create(draft, user.id).await?;
    db.commit().await?;
    Ok((StatusCode::CREATED, Json(bot.detail())))
}

async fn read_bot(bot: UsableBot, db: Db) -> Result<Json<BotDetail>> {
    db.commit().await?;
    Ok(Json(bot.detail()))
}

async fn update_bot(
    bot: EditableBot,
    user: CurrentUser,
    bots: Dep<dyn Bots>,
    db: Db,
    Json(changes): Json<BotPatch>,
) -> Result<Json<BotDetail>> {
    let updated = bots.update(&bot, changes, Some(user.id)).await?;
    db.commit().await?;
    Ok(Json(updated.detail()))
}

async fn delete_bot(bot: OwnedBot, bots: Dep<dyn Bots>, db: Db) -> Result<StatusCode> {
    bots.delete(&bot).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_grants(
    bot: EditableBot,
    access: Dep<dyn Access>,
    db: Db,
) -> Result<Json<Vec<BotGrantListItem>>> {
    let found = access.list_grants(&bot).await?;
    db.commit().await?;
    Ok(Json(found))
}

async fn put_grant(
    bot: OwnedBot,
    user: CurrentUser,
    access: Dep<dyn Access>,
    db: Db,
    Json(grant): Json<BotGrantCreate>,
) -> Result<Json<Vec<BotGrantListItem>>> {
    access.grant(&bot, &grant.email, grant.level, Some(user.id)).await?;
    let found = access.list_grants(&bot).await?;
    db.commit().await?;
    Ok(Json(found))
}

async fn delete_grant(
    bot: OwnedBot,
    Path((_name, email)): Path<(String, UserEmail)>,
    user: CurrentUser,
    access: Dep<dyn Access>,
    db: Db,
) -> Result<StatusCode> {
    access.revoke(&bot, &email, Some(user.id)).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn update_openness(
    bot: OwnedBot,
    user: CurrentUser,
    access: Dep<dyn Access>,
    db: Db,
    Json(change): Json<BotOpennessUpdate>,
) -> Result<Json<BotDetail>> {
    let updated = access.open(&bot, change.open_to_everyone, Some(user.id)).await?;
    db.commit().await?;
    Ok(Json(updated.detail()))
}
