use tanuki::http::{CurrentUser, Json, Path, Query, Router, StatusCode, UsableBot, delete, get};
use tanuki::memory::{PUBLIC_MEMORY_ACTOR, private_memory_actor};
use tanuki::prelude::*;

use crate::errors::MemoryError;
use crate::models::{Fact, Message};
use crate::queries;
use crate::schema::{FactDetail, MemoryFilter, MemoryListItem};

const PAGE: i64 = 30;

pub fn router() -> Router {
    Router::new()
        .route("/bots/{name}/messages", get(messages))
        .route("/bots/{name}/facts", get(list_facts))
        .route("/bots/{name}/facts/{fact_id}", delete(forget_fact))
}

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

async fn list_facts(user: CurrentUser, bot: UsableBot, db: Db) -> Result<Json<Vec<FactDetail>>> {
    let facts = queries::list_own_facts(&db, bot.id, user.id).await?;
    Ok(Json(facts.into_iter().map(Fact::detail).collect()))
}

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
