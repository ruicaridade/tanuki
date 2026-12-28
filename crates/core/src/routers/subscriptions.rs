use tanuki::http::{CurrentUser, EditableBot, Json, Path, Router, StatusCode, UsableBot, delete, get};
use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::schema::subscription::{SubscriptionCreate, SubscriptionDetail};
use tanuki::services::{Author, Subscriptions};

pub fn router() -> Router {
    Router::new()
        .route("/bots/{name}/subscriptions", get(list_subscriptions).post(create_subscription))
        .route("/bots/{name}/subscriptions/{subscription_id}", delete(delete_subscription))
}

async fn list_subscriptions(
    bot: UsableBot,
    subscriptions: Dep<dyn Subscriptions>,
    db: Db,
) -> Result<Json<Vec<SubscriptionDetail>>> {
    let found = subscriptions.list(&bot).await?;
    db.commit().await?;
    Ok(Json(found.iter().map(Subscription::detail).collect()))
}

async fn create_subscription(
    bot: EditableBot,
    user: CurrentUser,
    subscriptions: Dep<dyn Subscriptions>,
    db: Db,
    Json(draft): Json<SubscriptionCreate>,
) -> Result<(StatusCode, Json<SubscriptionDetail>)> {
    let created = subscriptions.subscribe(&bot, draft, &Author::user(&user)).await?;
    db.commit().await?;
    Ok((StatusCode::CREATED, Json(created.detail())))
}

async fn delete_subscription(
    bot: EditableBot,
    Path((_name, subscription_id)): Path<(String, Uuid)>,
    user: CurrentUser,
    subscriptions: Dep<dyn Subscriptions>,
    db: Db,
) -> Result<StatusCode> {
    subscriptions.unsubscribe(&bot, subscription_id, &user.actor_id(), Some(user.id)).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
