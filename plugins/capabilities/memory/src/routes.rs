use tanuki::http::{CurrentUser, Json, OpenApiRouter, Path, Query, StatusCode, UsableBot, routes};
use tanuki::memory::{PUBLIC_MEMORY_ACTOR, private_memory_actor};
use tanuki::prelude::*;

use crate::errors::MemoryError;
use crate::models::{Fact, Message};
use crate::queries;
use crate::schema::{FactDetail, MemoryFilter, MemoryListItem};

const PAGE: i64 = 30;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(messages)).routes(routes!(list_facts)).routes(routes!(forget_fact))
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

#[utoipa::path(
    get,
    path = "/bots/{name}/facts",
    tag = "memory",
    params(("name" = String, Path)),
    responses((status = OK, body = Vec<FactDetail>))
)]
async fn list_facts(user: CurrentUser, bot: UsableBot, db: Db) -> Result<Json<Vec<FactDetail>>> {
    let facts = queries::list_own_facts(&db, bot.id, user.id).await?;
    Ok(Json(facts.into_iter().map(Fact::detail).collect()))
}

#[utoipa::path(
    delete,
    path = "/bots/{name}/facts/{fact_id}",
    tag = "memory",
    params(("name" = String, Path), ("fact_id" = Uuid, Path)),
    responses((status = NO_CONTENT))
)]
async fn forget_fact(
    user: CurrentUser,
    bot: UsableBot,
    db: Db,
    Path((_name, fact_id)): Path<(String, Uuid)>,
) -> Result<StatusCode> {
    if !queries::delete_own_fact(&db, bot.id, user.id, fact_id).await? {
        return Err(MemoryError::FactNotFound { id: fact_id }.into());
    }

    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
