use tanuki::http::{Json, Router, UsableBot, get};
use tanuki::prelude::*;

use crate::queries;
use crate::schema::NoteDetail;

pub fn router() -> Router {
    Router::new().route("/bots/{name}/notes", get(list_notes))
}

async fn list_notes(bot: UsableBot, db: Db) -> Result<Json<Vec<NoteDetail>>> {
    Ok(Json(queries::list_notes(&db, bot.id).await?))
}
