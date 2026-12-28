use tanuki::http::{CurrentUser, Json, Path, Router, StatusCode, UsableBot, delete, get, post};
use tanuki::prelude::*;

use crate::accounts::Accounts;
use crate::schema::{ImessageDetail, ImessageLinkCreate, ImessageLinkDetail};

pub fn router() -> Router {
    Router::new()
        .route("/", get(read_imessage))
        .route("/bots/{name}/links", post(create_link))
        .route("/accounts/{handle}", delete(unlink_account))
}

async fn read_imessage(user: CurrentUser, accounts: Dep<Accounts>) -> Result<Json<ImessageDetail>> {
    Ok(Json(accounts.read(&user).await?))
}

async fn create_link(
    user: CurrentUser,
    bot: UsableBot,
    accounts: Dep<Accounts>,
    db: Db,
    Json(draft): Json<ImessageLinkCreate>,
) -> Result<(StatusCode, Json<ImessageLinkDetail>)> {
    let link = accounts.create_link(&user, &bot, &draft.handle).await?;
    db.commit().await?;
    Ok((StatusCode::CREATED, Json(link)))
}

async fn unlink_account(
    user: CurrentUser,
    accounts: Dep<Accounts>,
    db: Db,
    Path(handle): Path<String>,
) -> Result<StatusCode> {
    accounts.unlink(&user, &handle).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
