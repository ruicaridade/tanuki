use axum::response::{Html, IntoResponse, Redirect};
use tanuki::http::{AdminUser, ErrorDetail, OpenApiRouter, Path, Query, header, routes};
use tanuki::prelude::*;
use tanuki::schema::bot::BotName;
use tanuki::services::Bots;

use crate::errors::SetupError;
use crate::schema::{SetupCallback, SetupStart};
use crate::settings::GithubSettings;
use crate::setup::SetupService;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(start_setup)).routes(routes!(finish_setup))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/app",
    tag = "github",
    params(("name" = inline(BotName), Path), SetupStart),
    responses(
        (status = OK, body = String, content_type = "text/html"),
        (status = BAD_REQUEST, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = SERVICE_UNAVAILABLE, body = ErrorDetail),
    )
)]
async fn start_setup(
    user: AdminUser,
    db: Db,
    bots: Dep<dyn Bots>,
    setups: Dep<SetupService>,
    settings: Dep<GithubSettings>,
    Path(name): Path<BotName>,
    Query(request): Query<SetupStart>,
) -> Result<impl IntoResponse> {
    let owner = request.owner.or_else(|| settings.owner.clone()).ok_or(SetupError::OwnerMissing)?;
    let bot = bots.get(&name).await?;
    let page = setups.start(&bot, owner, request.personal, user.id).await?;

    db.commit().await?;
    let policy = format!(
        "default-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action {}",
        settings.web()
    );
    Ok(([(header::CONTENT_SECURITY_POLICY, policy)], Html(page)))
}

#[utoipa::path(
    get,
    path = "/apps/callback",
    tag = "github",
    params(SetupCallback),
    responses(
        (status = SEE_OTHER),
        (status = BAD_REQUEST, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = BAD_GATEWAY, body = ErrorDetail),
        (status = SERVICE_UNAVAILABLE, body = ErrorDetail),
    )
)]
async fn finish_setup(
    db: Db,
    setups: Dep<SetupService>,
    Query(callback): Query<SetupCallback>,
) -> Result<Redirect> {
    let installation = setups.finish(&callback.state, &callback.code).await?;

    db.commit().await?;
    Ok(Redirect::to(&installation))
}
