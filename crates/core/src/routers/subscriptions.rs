use tanuki::http::{
    CurrentUser, EditableBot, ErrorDetail, InvalidDetail, Json, OpenApiRouter, Path, StatusCode, UsableBot,
    routes,
};
use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::schema::subscription::{SubscriptionCreate, SubscriptionDetail};
use tanuki::services::{Author, Subscriptions};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list_subscriptions, create_subscription))
        .routes(routes!(delete_subscription))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/subscriptions",
    tag = "subscriptions",
    params(("name" = String, Path)),
    responses(
        (status = OK, body = Vec<SubscriptionDetail>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn list_subscriptions(
    bot: UsableBot,
    subscriptions: Dep<dyn Subscriptions>,
    db: Db,
) -> Result<Json<Vec<SubscriptionDetail>>> {
    let found = subscriptions.list(&bot).await?;
    db.commit().await?;
    Ok(Json(found.iter().map(Subscription::detail).collect()))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/subscriptions",
    tag = "subscriptions",
    params(("name" = String, Path)),
    request_body = SubscriptionCreate,
    responses(
        (status = CREATED, body = SubscriptionDetail),
        (status = BAD_REQUEST, body = ErrorDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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

#[utoipa::path(
    delete,
    path = "/bots/{name}/subscriptions/{subscription_id}",
    tag = "subscriptions",
    params(("name" = String, Path), ("subscription_id" = Uuid, Path)),
    responses(
        (status = NO_CONTENT),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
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
