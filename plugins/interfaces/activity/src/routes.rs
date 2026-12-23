use tanuki::http::{CurrentUser, Json, OpenApiRouter, Query, routes};
use tanuki::prelude::*;

use crate::schema::{EventFilter, EventListItem, TurnFilter, TurnListItem, UsageDetail, UsageFilter};
use crate::service::ActivityService;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(usage)).routes(routes!(turns)).routes(routes!(events))
}

#[utoipa::path(
    get,
    path = "/usage",
    tag = "activity",
    params(UsageFilter),
    responses((status = OK, body = UsageDetail))
)]
async fn usage(
    user: CurrentUser,
    activity: Dep<ActivityService>,
    Query(filter): Query<UsageFilter>,
) -> Result<Json<UsageDetail>> {
    Ok(Json(activity.usage(&user, &filter).await?))
}

#[utoipa::path(
    get,
    path = "/turns",
    tag = "activity",
    params(TurnFilter),
    responses((status = OK, body = Vec<TurnListItem>))
)]
async fn turns(
    user: CurrentUser,
    activity: Dep<ActivityService>,
    Query(filter): Query<TurnFilter>,
) -> Result<Json<Vec<TurnListItem>>> {
    Ok(Json(activity.turns(&user, &filter).await?))
}

#[utoipa::path(
    get,
    path = "/events",
    tag = "activity",
    params(EventFilter),
    responses((status = OK, body = Vec<EventListItem>))
)]
async fn events(
    user: CurrentUser,
    activity: Dep<ActivityService>,
    Query(filter): Query<EventFilter>,
) -> Result<Json<Vec<EventListItem>>> {
    Ok(Json(activity.events(&user, &filter).await?))
}
