use std::collections::BTreeSet;

use sqlx::types::Json;
use sqlx::{query, query_as, query_scalar};
use tanuki::Result;
use tanuki::clock::utc_now;
use tanuki::db::Db;
use tanuki::models::Subscription;
use tanuki::schema::conversation::Conversation;
use tanuki::schema::subscription::{SubscriptionCreate, SubscriptionFilter};
use tanuki::services::Author;
use uuid::Uuid;

pub use tanuki::queries::subscription::*;

pub async fn list_active_subscriptions(
    db: &Db,
    event_type: &str,
    only: Option<&BTreeSet<Uuid>>,
) -> Result<Vec<Subscription>> {
    let only: Option<Vec<Uuid>> = only.map(|ids| ids.iter().copied().collect());
    let query = query_as!(
        Subscription,
        r#"SELECT id, bot_id, event_type, filter AS "filter: _", instruction, delivery AS "delivery: _",
            origin AS "origin: _", created_by, created_by_user_id, expires_at, home AS "home: _", created_at
        FROM subscriptions
        WHERE event_type = $1 AND (expires_at IS NULL OR expires_at > $2)
            AND ($3::uuid[] IS NULL OR id = ANY($3))
        ORDER BY created_at, id"#,
        event_type,
        utc_now(),
        only as Option<Vec<Uuid>>
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_bot_event_types(db: &Db, bot_id: Uuid) -> Result<Vec<String>> {
    let query = query_scalar!("SELECT DISTINCT event_type FROM subscriptions WHERE bot_id = $1", bot_id);
    Ok(query.fetch_all(db).await?)
}

pub async fn exists_matching_subscription(
    db: &Db,
    bot_id: Uuid,
    event_type: &str,
    filter: &SubscriptionFilter,
) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM subscriptions WHERE bot_id = $1 AND event_type = $2 AND filter = $3
        ) AS "exists!""#,
        bot_id,
        event_type,
        Json(filter) as _
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn create_subscription(
    db: &Db,
    bot_id: Uuid,
    draft: &SubscriptionCreate,
    author: &Author,
) -> Result<Subscription> {
    let query = query_as!(
        Subscription,
        r#"INSERT INTO subscriptions
            (id, bot_id, event_type, filter, instruction, delivery, origin,
            created_by, created_by_user_id, expires_at, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        RETURNING id, bot_id, event_type, filter AS "filter: _", instruction, delivery AS "delivery: _",
            origin AS "origin: _", created_by, created_by_user_id, expires_at, home AS "home: _", created_at"#,
        Uuid::now_v7(),
        bot_id,
        draft.event_type.as_str(),
        Json(&draft.filter) as _,
        draft.instruction.as_deref(),
        draft.delivery as _,
        author.origin as _,
        author.name,
        author.user_id,
        draft.expires_at,
        utc_now()
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_subscription_home(db: &Db, subscription_id: Uuid, home: &Conversation) -> Result {
    query!("UPDATE subscriptions SET home = $2 WHERE id = $1", subscription_id, Json(home) as _)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn delete_subscription(db: &Db, subscription_id: Uuid) -> Result {
    query!("DELETE FROM subscriptions WHERE id = $1", subscription_id).execute(db).await?;
    Ok(())
}
