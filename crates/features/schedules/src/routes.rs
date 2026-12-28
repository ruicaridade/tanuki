use tanuki::http::{CurrentUser, EditableBot, Json, Path, Router, StatusCode, post};
use tanuki::prelude::*;
use tanuki::services::Author;

use crate::schema::{ScheduleCreate, ScheduleDetail, ScheduleRunDetail};
use crate::service::ScheduleService;

pub fn router() -> Router {
    Router::new()
        .route("/bots/{name}", post(create_schedule))
        .route("/bots/{name}/{subscription_id}/runs", post(run_schedule))
}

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
