use axum::response::IntoResponse;
use tanuki::http::{CurrentUser, Json, LogoutPath, OpenApiRouter, OptionalUser, header, routes};
use tanuki::prelude::*;
use tanuki::schema::avatar::BotAvatar;

use crate::schema::{AvatarLayerDetail, SignInDetail, Workspace};
use crate::service::{self, DashboardService};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(sign_in))
        .routes(routes!(workspace))
        .routes(routes!(portrait_layers, portrait))
}

#[utoipa::path(
    get,
    path = "/sign-in",
    tag = "dashboard",
    responses((status = OK, body = SignInDetail))
)]
async fn sign_in(dashboard: Dep<DashboardService>) -> Json<SignInDetail> {
    Json(dashboard.sign_in())
}

#[utoipa::path(
    get,
    path = "/workspace",
    tag = "dashboard",
    responses((status = OK, body = Workspace))
)]
async fn workspace(
    OptionalUser(user): OptionalUser,
    dashboard: Dep<DashboardService>,
    scope: Scope,
    db: Db,
) -> Result<impl IntoResponse> {
    let workspace = match user {
        Some(user) => {
            let logout_path = scope.peek::<LogoutPath>().map(|path| path.0.to_owned());
            Workspace::SignedIn(Box::new(dashboard.workspace(&user, logout_path).await?))
        }
        None => Workspace::SignedOut(dashboard.sign_in()),
    };

    db.commit().await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(workspace)))
}

#[utoipa::path(
    get,
    path = "/portrait",
    tag = "dashboard",
    responses((status = OK, body = Vec<AvatarLayerDetail>))
)]
async fn portrait_layers(_user: CurrentUser) -> Json<Vec<AvatarLayerDetail>> {
    Json(service::portrait_layers())
}

#[utoipa::path(
    post,
    path = "/portrait",
    tag = "dashboard",
    request_body = BotAvatar,
    responses((status = OK, body = String, content_type = "application/json"))
)]
async fn portrait(_user: CurrentUser, Json(avatar): Json<BotAvatar>) -> Json<String> {
    Json(service::portrait(&avatar))
}
