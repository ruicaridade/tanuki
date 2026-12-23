use tanuki::http::{CurrentUser, Json, OpenApiRouter, Path, StatusCode, UsableBot, routes};
use tanuki::prelude::*;

use crate::accounts::Accounts;
use crate::schema::{ImessageDetail, ImessageLinkCreate, ImessageLinkDetail};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(read_imessage))
        .routes(routes!(create_link))
        .routes(routes!(unlink_account))
}

#[utoipa::path(get, path = "/", tag = "imessage", responses((status = OK, body = ImessageDetail)))]
async fn read_imessage(user: CurrentUser, accounts: Dep<Accounts>) -> Result<Json<ImessageDetail>> {
    Ok(Json(accounts.read(&user).await?))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/links",
    tag = "imessage",
    params(("name" = String, Path)),
    request_body = ImessageLinkCreate,
    responses((status = CREATED, body = ImessageLinkDetail))
)]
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

#[utoipa::path(
    delete,
    path = "/accounts/{handle}",
    tag = "imessage",
    params(("handle" = String, Path)),
    responses((status = NO_CONTENT))
)]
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
