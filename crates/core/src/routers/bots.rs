use tanuki::http::{
    CurrentUser, EditableBot, ErrorDetail, InvalidDetail, Json, OpenApiRouter, OwnedBot, Path, StatusCode,
    UsableBot, routes,
};
use tanuki::prelude::*;
use tanuki::schema::access::{BotGrantCreate, BotGrantListItem, BotOpennessUpdate};
use tanuki::schema::bot::{BotCreate, BotDetail, BotListItem, BotPatch};
use tanuki::schema::identity::UserEmail;
use tanuki::services::{Access, Bots};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list_bots, create_bot))
        .routes(routes!(read_bot, update_bot, delete_bot))
        .routes(routes!(list_grants, put_grant))
        .routes(routes!(delete_grant))
        .routes(routes!(update_openness))
}

#[utoipa::path(
    get,
    path = "/bots",
    tag = "bots",
    responses((status = OK, body = Vec<BotListItem>), (status = UNAUTHORIZED, body = ErrorDetail))
)]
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

#[utoipa::path(
    post,
    path = "/bots",
    tag = "bots",
    request_body = BotCreate,
    responses(
        (status = CREATED, body = BotDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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

#[utoipa::path(
    get,
    path = "/bots/{name}",
    tag = "bots",
    params(("name" = String, Path)),
    responses(
        (status = OK, body = BotDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn read_bot(bot: UsableBot, db: Db) -> Result<Json<BotDetail>> {
    db.commit().await?;
    Ok(Json(bot.detail()))
}

#[utoipa::path(
    patch,
    path = "/bots/{name}",
    tag = "bots",
    params(("name" = String, Path)),
    request_body = BotPatch,
    responses(
        (status = OK, body = BotDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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

#[utoipa::path(
    delete,
    path = "/bots/{name}",
    tag = "bots",
    params(("name" = String, Path)),
    responses(
        (status = NO_CONTENT),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
    )
)]
async fn delete_bot(bot: OwnedBot, bots: Dep<dyn Bots>, db: Db) -> Result<StatusCode> {
    bots.delete(&bot).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/bots/{name}/grants",
    tag = "bots",
    params(("name" = String, Path)),
    responses(
        (status = OK, body = Vec<BotGrantListItem>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn list_grants(
    bot: EditableBot,
    access: Dep<dyn Access>,
    db: Db,
) -> Result<Json<Vec<BotGrantListItem>>> {
    let found = access.list_grants(&bot).await?;
    db.commit().await?;
    Ok(Json(found))
}

#[utoipa::path(
    put,
    path = "/bots/{name}/grants",
    tag = "bots",
    params(("name" = String, Path)),
    request_body = BotGrantCreate,
    responses(
        (status = OK, body = Vec<BotGrantListItem>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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

#[utoipa::path(
    delete,
    path = "/bots/{name}/grants/{email}",
    tag = "bots",
    params(("name" = String, Path), ("email" = UserEmail, Path)),
    responses(
        (status = NO_CONTENT),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
    )
)]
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

#[utoipa::path(
    put,
    path = "/bots/{name}/openness",
    tag = "bots",
    params(("name" = String, Path)),
    request_body = BotOpennessUpdate,
    responses(
        (status = OK, body = BotDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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
