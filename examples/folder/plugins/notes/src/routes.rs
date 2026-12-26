use tanuki::http::{Json, OpenApiRouter, UsableBot, routes};
use tanuki::prelude::*;

use crate::queries;
use crate::schema::NoteDetail;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(list_notes))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/notes",
    tag = "notes",
    params(("name" = String, Path)),
    responses((status = OK, body = Vec<NoteDetail>))
)]
async fn list_notes(bot: UsableBot, db: Db) -> Result<Json<Vec<NoteDetail>>> {
    Ok(Json(queries::list_notes(&db, bot.id).await?))
}
