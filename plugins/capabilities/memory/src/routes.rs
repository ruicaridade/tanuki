use tanuki::http::{CurrentUser, Json, OpenApiRouter, Query, UsableBot, routes};
use tanuki::memory::{PUBLIC_MEMORY_ACTOR, private_memory_actor};
use tanuki::prelude::*;

use crate::models::Message;
use crate::queries;
use crate::schema::{MemoryFilter, MemoryListItem};

const PAGE: i64 = 30;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(messages))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/messages",
    tag = "memory",
    params(("name" = String, Path), MemoryFilter),
    responses((status = OK, body = Vec<MemoryListItem>))
)]
async fn messages(
    user: CurrentUser,
    bot: UsableBot,
    db: Db,
    Query(filter): Query<MemoryFilter>,
) -> Result<Json<Vec<MemoryListItem>>> {
    let actors = [PUBLIC_MEMORY_ACTOR.to_owned(), private_memory_actor(&["api", &user.actor_id()])];
    let found = queries::list_recent_messages(&db, bot.id, &actors, &filter, PAGE).await?;
    Ok(Json(found.into_iter().map(Message::list_item).collect()))
}
