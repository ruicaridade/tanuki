use axum::response::IntoResponse;
use tanuki::http::{AdminUser, Json, OpenApiRouter, Path, StatusCode, routes};
use tanuki::prelude::*;
use tanuki::schema::skill::SkillName;

use crate::schema::{LibraryDetail, PackageCreate, RefreshCreate, SkillPatch};
use crate::service::PackageService;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(library, install))
        .routes(routes!(refresh))
        .routes(routes!(toggle))
        .routes(routes!(remove))
}

#[utoipa::path(
    get,
    path = "/packages",
    tag = "system skills",
    responses((status = OK, body = LibraryDetail))
)]
async fn library(_user: AdminUser, packages: Dep<PackageService>) -> Result<Json<LibraryDetail>> {
    Ok(Json(packages.library().await?))
}

#[utoipa::path(
    post,
    path = "/packages",
    tag = "system skills",
    request_body = PackageCreate,
    responses((status = ACCEPTED, body = ()))
)]
async fn install(
    user: AdminUser,
    packages: Dep<PackageService>,
    db: Db,
    Json(draft): Json<PackageCreate>,
) -> Result<impl IntoResponse> {
    packages.install(&draft, user.id).await?;
    db.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(())))
}

#[utoipa::path(
    post,
    path = "/packages/{package_id}/refresh",
    tag = "system skills",
    params(("package_id" = Uuid, Path)),
    request_body = RefreshCreate,
    responses((status = ACCEPTED, body = ()))
)]
async fn refresh(
    user: AdminUser,
    packages: Dep<PackageService>,
    db: Db,
    Path(package_id): Path<Uuid>,
    Json(draft): Json<RefreshCreate>,
) -> Result<impl IntoResponse> {
    packages.refresh(package_id, user.id, draft.token.as_ref()).await?;
    db.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(())))
}

#[utoipa::path(
    patch,
    path = "/packages/{package_id}/skills/{name}",
    tag = "system skills",
    params(("package_id" = Uuid, Path), ("name" = inline(SkillName), Path)),
    request_body = SkillPatch,
    responses((status = NO_CONTENT))
)]
async fn toggle(
    user: AdminUser,
    packages: Dep<PackageService>,
    db: Db,
    Path((package_id, name)): Path<(Uuid, SkillName)>,
    Json(patch): Json<SkillPatch>,
) -> Result<StatusCode> {
    packages.toggle(package_id, &name, &patch, user.id).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    path = "/packages/{package_id}",
    tag = "system skills",
    params(("package_id" = Uuid, Path)),
    responses((status = NO_CONTENT))
)]
async fn remove(
    user: AdminUser,
    packages: Dep<PackageService>,
    db: Db,
    Path(package_id): Path<Uuid>,
) -> Result<StatusCode> {
    packages.remove(package_id, user.id).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
