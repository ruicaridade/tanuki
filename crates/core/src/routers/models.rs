use tanuki::http::{AdminUser, ErrorDetail, InvalidDetail, Json, OpenApiRouter, Path, StatusCode, routes};
use tanuki::prelude::*;
use tanuki::schema::model::{ModelCreate, ModelDefaultUpdate, ModelDetail, ModelId, ModelProviderListItem};

use crate::services::ModelService;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list_models, create_model))
        .routes(routes!(list_model_providers))
        .routes(routes!(update_default_model))
        .routes(routes!(update_model, delete_model))
}

#[utoipa::path(
    get,
    path = "/models",
    tag = "models",
    responses(
        (status = OK, body = Vec<ModelDetail>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
    )
)]
async fn list_models(_admin: AdminUser, models: Dep<ModelService>, db: Db) -> Result<Json<Vec<ModelDetail>>> {
    let found = models.list().await?;
    db.commit().await?;
    Ok(Json(found))
}

#[utoipa::path(
    get,
    path = "/models/providers",
    tag = "models",
    responses(
        (status = OK, body = Vec<ModelProviderListItem>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
    )
)]
async fn list_model_providers(
    _admin: AdminUser,
    models: Dep<ModelService>,
    db: Db,
) -> Result<Json<Vec<ModelProviderListItem>>> {
    let found = models.list_providers().await?;
    db.commit().await?;
    Ok(Json(found))
}

#[utoipa::path(
    post,
    path = "/models",
    tag = "models",
    request_body = ModelCreate,
    responses(
        (status = CREATED, body = Vec<ModelDetail>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn create_model(
    _admin: AdminUser,
    models: Dep<ModelService>,
    db: Db,
    Json(draft): Json<ModelCreate>,
) -> Result<(StatusCode, Json<Vec<ModelDetail>>)> {
    models.create(draft).await?;
    let saved = models.list().await?;
    db.commit().await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

#[utoipa::path(
    put,
    path = "/models/default",
    tag = "models",
    request_body = ModelDefaultUpdate,
    responses(
        (status = OK, body = Vec<ModelDetail>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn update_default_model(
    _admin: AdminUser,
    models: Dep<ModelService>,
    db: Db,
    Json(chosen): Json<ModelDefaultUpdate>,
) -> Result<Json<Vec<ModelDetail>>> {
    models.choose_default(&chosen.model_id).await?;
    let saved = models.list().await?;
    db.commit().await?;
    Ok(Json(saved))
}

#[utoipa::path(
    put,
    path = "/models/{id}",
    tag = "models",
    params(("id" = ModelId, Path)),
    request_body = ModelCreate,
    responses(
        (status = OK, body = Vec<ModelDetail>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn update_model(
    _admin: AdminUser,
    Path(id): Path<ModelId>,
    models: Dep<ModelService>,
    db: Db,
    Json(draft): Json<ModelCreate>,
) -> Result<Json<Vec<ModelDetail>>> {
    models.update(&id, draft).await?;
    let saved = models.list().await?;
    db.commit().await?;
    Ok(Json(saved))
}

#[utoipa::path(
    delete,
    path = "/models/{id}",
    tag = "models",
    params(("id" = ModelId, Path)),
    responses(
        (status = NO_CONTENT),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
    )
)]
async fn delete_model(
    _admin: AdminUser,
    Path(id): Path<ModelId>,
    models: Dep<ModelService>,
    db: Db,
) -> Result<StatusCode> {
    models.delete(&id).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
