use tanuki::http::{CurrentUser, Json, OpenApiRouter, Path, StatusCode, UsableBot, routes};
use tanuki::prelude::*;

use crate::accounts::Accounts;
use crate::schema::{TelegramDetail, TelegramLinkDetail};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(read_telegram))
        .routes(routes!(create_link))
        .routes(routes!(unlink_account))
}

#[utoipa::path(get, path = "/", tag = "telegram", responses((status = OK, body = TelegramDetail)))]
async fn read_telegram(user: CurrentUser, accounts: Dep<Accounts>) -> Result<Json<TelegramDetail>> {
    Ok(Json(accounts.read(&user).await?))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/links",
    tag = "telegram",
    params(("name" = String, Path)),
    responses((status = CREATED, body = TelegramLinkDetail))
)]
async fn create_link(
    user: CurrentUser,
    bot: UsableBot,
    accounts: Dep<Accounts>,
    db: Db,
) -> Result<(StatusCode, Json<TelegramLinkDetail>)> {
    let link = accounts.create_link(&user, &bot).await?;
    db.commit().await?;
    Ok((StatusCode::CREATED, Json(link)))
}

#[utoipa::path(
    delete,
    path = "/accounts/{telegram_id}",
    tag = "telegram",
    params(("telegram_id" = i64, Path)),
    responses((status = NO_CONTENT))
)]
async fn unlink_account(
    user: CurrentUser,
    accounts: Dep<Accounts>,
    db: Db,
    Path(telegram_id): Path<i64>,
) -> Result<StatusCode> {
    accounts.unlink(&user, telegram_id).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
