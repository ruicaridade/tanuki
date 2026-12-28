use tanuki::http::{CurrentUser, Json, Router, get};
use tanuki::prelude::*;

use crate::services::status::{StatusListItem, StatusService};

pub fn router() -> Router {
    Router::new().route("/statuses", get(list_statuses))
}

async fn list_statuses(user: CurrentUser, statuses: Dep<StatusService>) -> Result<Json<Vec<StatusListItem>>> {
    Ok(Json(statuses.list(&user).await?))
}
