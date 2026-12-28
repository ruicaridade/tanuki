use axum::response::{Html, IntoResponse, Redirect};
use tanuki::http::{AdminUser, Path, Query, Router, get, header};
use tanuki::prelude::*;
use tanuki::schema::bot::BotName;
use tanuki::services::Bots;

use crate::errors::SetupError;
use crate::schema::{SetupCallback, SetupStart};
use crate::settings::GithubSettings;
use crate::setup::SetupService;

pub fn router() -> Router {
    Router::new().route("/bots/{name}/app", get(start_setup)).route("/apps/callback", get(finish_setup))
}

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

async fn finish_setup(
    db: Db,
    setups: Dep<SetupService>,
    Query(callback): Query<SetupCallback>,
) -> Result<Redirect> {
    let installation = setups.finish(&callback.state, &callback.code).await?;

    db.commit().await?;
    Ok(Redirect::to(&installation))
}
