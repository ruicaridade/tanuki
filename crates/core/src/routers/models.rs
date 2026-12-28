use tanuki::http::{AdminUser, Json, Path, Router, StatusCode, get, put};
use tanuki::prelude::*;
use tanuki::schema::model::{ModelCreate, ModelDefaultUpdate, ModelDetail, ModelId, ModelProviderListItem};

use crate::services::ModelService;

pub fn router() -> Router {
    Router::new()
        .route("/models", get(list_models).post(create_model))
        .route("/models/providers", get(list_model_providers))
        .route("/models/default", put(update_default_model))
        .route("/models/{id}", put(update_model).delete(delete_model))
}

async fn list_models(_admin: AdminUser, models: Dep<ModelService>, db: Db) -> Result<Json<Vec<ModelDetail>>> {
    let found = models.list().await?;
    db.commit().await?;
    Ok(Json(found))
}

async fn list_model_providers(
    _admin: AdminUser,
    models: Dep<ModelService>,
    db: Db,
) -> Result<Json<Vec<ModelProviderListItem>>> {
    let found = models.list_providers().await?;
    db.commit().await?;
    Ok(Json(found))
}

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
