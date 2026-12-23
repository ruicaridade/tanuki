use tanuki::http::{CurrentUser, EditableBot, ErrorDetail, Json, OpenApiRouter, Path, StatusCode, routes};
use tanuki::prelude::*;
use tanuki::services::Author;

use crate::schema::{ScheduleCreate, ScheduleDetail, ScheduleRunDetail};
use crate::service::ScheduleService;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(create_schedule)).routes(routes!(run_schedule))
}

#[utoipa::path(
    post,
    path = "/bots/{name}",
    tag = "schedules",
    params(("name" = String, Path)),
    responses(
        (status = CREATED, body = ScheduleDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail)
    )
)]
async fn create_schedule(
    bot: EditableBot,
    user: CurrentUser,
    schedules: Dep<ScheduleService>,
    db: Db,
    Json(draft): Json<ScheduleCreate>,
) -> Result<(StatusCode, Json<ScheduleDetail>)> {
    let created = schedules.create(&bot, draft, &Author::user(&user)).await?;
    db.commit().await?;
    Ok((StatusCode::CREATED, Json(created)))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/{subscription_id}/runs",
    tag = "schedules",
    params(("name" = String, Path), ("subscription_id" = Uuid, Path)),
    responses(
        (status = ACCEPTED, body = ScheduleRunDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail)
    )
)]
async fn run_schedule(
    bot: EditableBot,
    Path(target): Path<(String, Uuid)>,
    schedules: Dep<ScheduleService>,
    db: Db,
) -> Result<(StatusCode, Json<ScheduleRunDetail>)> {
    let (_, subscription_id) = target;
    let run = schedules.run_now(&bot, subscription_id).await?;
    db.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(run)))
}
