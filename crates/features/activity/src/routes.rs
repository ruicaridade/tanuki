use tanuki::http::{CurrentUser, Json, Query, Router, get};
use tanuki::prelude::*;

use crate::schema::{EventFilter, EventListItem, TurnFilter, TurnListItem, UsageDetail, UsageFilter};
use crate::service::ActivityService;

pub fn router() -> Router {
    Router::new().route("/usage", get(usage)).route("/turns", get(turns)).route("/events", get(events))
}

async fn usage(
    user: CurrentUser,
    activity: Dep<ActivityService>,
    Query(filter): Query<UsageFilter>,
) -> Result<Json<UsageDetail>> {
    Ok(Json(activity.usage(&user, &filter).await?))
}

async fn turns(
    user: CurrentUser,
    activity: Dep<ActivityService>,
    Query(filter): Query<TurnFilter>,
) -> Result<Json<Vec<TurnListItem>>> {
    Ok(Json(activity.turns(&user, &filter).await?))
}

async fn events(
    user: CurrentUser,
    activity: Dep<ActivityService>,
    Query(filter): Query<EventFilter>,
) -> Result<Json<Vec<EventListItem>>> {
    Ok(Json(activity.events(&user, &filter).await?))
}
