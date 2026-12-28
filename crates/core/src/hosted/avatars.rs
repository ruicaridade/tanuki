use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::IntoResponse;
use tanuki::avatars;
use tanuki::http::{ErrorDetail, OpenApiRouter, Path, routes};
use tanuki::prelude::*;
use tanuki::queries::bot as bots;

const SIZE: u32 = 256;
const IMMUTABLE: &str = "public, max-age=31536000, immutable";

#[derive(Debug, thiserror::Error, Failure)]
#[error("no bot has that avatar")]
#[failure(status = NOT_FOUND, name = "AvatarNotFoundError")]
struct AvatarNotFound;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(read_avatar))
}

pub fn path(bot: &Bot) -> String {
    format!("/avatars/{}/{}.png", bot.id, avatars::digest(&bot.avatar))
}

#[utoipa::path(
    get,
    path = "/avatars/{bot_id}/{image}",
    tag = "avatars",
    params(("bot_id" = Uuid, Path), ("image" = String, Path, description = "The avatar's digest, as <digest>.png")),
    responses(
        (status = OK, body = Vec<u8>, content_type = "image/png"),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn read_avatar(db: Db, Path((bot_id, image)): Path<(Uuid, String)>) -> Result<impl IntoResponse> {
    let bot = bots::find_bot_by_id(&db, bot_id).await?.ok_or(AvatarNotFound)?;

    if image.strip_suffix(".png") != Some(&avatars::digest(&bot.avatar)) {
        return Err(AvatarNotFound.into());
    }

    db.commit().await?;

    let picture = avatars::render(&bot.avatar, SIZE).await?;
    Ok(([(CONTENT_TYPE, "image/png"), (CACHE_CONTROL, IMMUTABLE)], picture))
}
