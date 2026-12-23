use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{query, query_as};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::models::Subscription;
use tanuki::schema::conversation::Conversation;
use uuid::Uuid;

pub async fn list_active_subscriptions(
    db: &Db,
    bot_id: Uuid,
    event_type: &str,
    now: DateTime<Utc>,
) -> Result<Vec<Subscription>> {
    let query = query_as!(
        Subscription,
        r#"SELECT id, bot_id, event_type, filter AS "filter: _", instruction, delivery AS "delivery: _",
                origin AS "origin: _", created_by, created_by_user_id, expires_at, home AS "home: _", created_at
        FROM subscriptions
        WHERE bot_id = $1 AND event_type = $2 AND (expires_at IS NULL OR expires_at > $3)
        ORDER BY created_at, id"#,
        bot_id,
        event_type,
        now
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn update_subscription_home(db: &Db, subscription_id: Uuid, home: &Conversation) -> Result {
    query!("UPDATE subscriptions SET home = $2 WHERE id = $1", subscription_id, Json(home) as _)
        .execute(db)
        .await?;
    Ok(())
}
