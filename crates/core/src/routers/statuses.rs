use tanuki::http::{CurrentUser, ErrorDetail, Json, OpenApiRouter, routes};
use tanuki::prelude::*;

use crate::services::status::{StatusListItem, StatusService};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(list_statuses))
}

#[utoipa::path(
    get,
    path = "/statuses",
    tag = "bots",
    responses((status = OK, body = Vec<StatusListItem>), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn list_statuses(user: CurrentUser, statuses: Dep<StatusService>) -> Result<Json<Vec<StatusListItem>>> {
    Ok(Json(statuses.list(&user).await?))
}
