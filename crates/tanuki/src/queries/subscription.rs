use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{query, query_as};
use uuid::Uuid;

use crate::db::Db;
use crate::error::Result;
use crate::models::Subscription;
use crate::schema::conversation::Conversation;

pub async fn find_subscription(db: &Db, subscription_id: Uuid) -> Result<Option<Subscription>> {
    let query = query_as!(
        Subscription,
        r#"SELECT id, bot_id, event_type, filter AS "filter: _", instruction, delivery AS "delivery: _",
                origin AS "origin: _", created_by, created_by_user_id, expires_at, home AS "home: _", created_at
        FROM subscriptions
        WHERE id = $1"#,
        subscription_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_bot_subscriptions(db: &Db, bot_id: Uuid) -> Result<Vec<Subscription>> {
    let query = query_as!(
        Subscription,
        r#"SELECT id, bot_id, event_type, filter AS "filter: _", instruction, delivery AS "delivery: _",
                origin AS "origin: _", created_by, created_by_user_id, expires_at, home AS "home: _", created_at
        FROM subscriptions
        WHERE bot_id = $1 ORDER BY created_at, id"#,
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_active_subscriptions(
    db: &Db,
    event_type: &str,
    now: DateTime<Utc>,
    bot_id: Option<Uuid>,
) -> Result<Vec<Subscription>> {
    let query = query_as!(
        Subscription,
        r#"SELECT id, bot_id, event_type, filter AS "filter: _", instruction, delivery AS "delivery: _",
                origin AS "origin: _", created_by, created_by_user_id, expires_at, home AS "home: _", created_at
        FROM subscriptions
        WHERE event_type = $1 AND (expires_at IS NULL OR expires_at > $2)
            AND ($3::uuid IS NULL OR bot_id = $3)
        ORDER BY created_at, id"#,
        event_type,
        now,
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn update_subscription_home(db: &Db, subscription_id: Uuid, home: &Conversation) -> Result {
    let query = query!("UPDATE subscriptions SET home = $2 WHERE id = $1", subscription_id, Json(home) as _);
    query.execute(db).await?;
    Ok(())
}
