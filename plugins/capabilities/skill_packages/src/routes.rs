use axum::response::IntoResponse;
use tanuki::http::{AdminUser, Json, Path, Router, StatusCode, delete, get, patch, post};
use tanuki::prelude::*;
use tanuki::schema::skill::SkillName;

use crate::schema::{LibraryDetail, PackageCreate, RefreshCreate, SkillPatch};
use crate::service::PackageService;

pub fn router() -> Router {
    Router::new()
        .route("/packages", get(library).post(install))
        .route("/packages/{package_id}/refresh", post(refresh))
        .route("/packages/{package_id}/skills/{name}", patch(toggle))
        .route("/packages/{package_id}", delete(remove))
}

async fn library(_user: AdminUser, packages: Dep<PackageService>) -> Result<Json<LibraryDetail>> {
    Ok(Json(packages.library().await?))
}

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
