use tanuki::http::{CurrentUser, Json, Path, Router, StatusCode, UsableBot, delete, get, post};
use tanuki::prelude::*;

use crate::accounts::Accounts;
use crate::schema::{TelegramDetail, TelegramLinkDetail};

pub fn router() -> Router {
    Router::new()
        .route("/", get(read_telegram))
        .route("/bots/{name}/links", post(create_link))
        .route("/accounts/{telegram_id}", delete(unlink_account))
}

async fn read_telegram(user: CurrentUser, accounts: Dep<Accounts>) -> Result<Json<TelegramDetail>> {
    Ok(Json(accounts.read(&user).await?))
}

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
