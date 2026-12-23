use chrono::{DateTime, Utc};
use sqlx::{query, query_as, query_scalar};
use tanuki::prelude::*;

use crate::models::AgentToken;

pub async fn count_tokens(db: &Db, user_id: Uuid) -> Result<i64> {
    let query =
        query_scalar!(r#"SELECT count(*) AS "count!" FROM agent_access_tokens WHERE user_id = $1"#, user_id);
    Ok(query.fetch_one(db).await?)
}

pub async fn list_tokens(db: &Db, user_id: Uuid) -> Result<Vec<AgentToken>> {
    let query = query_as!(
        AgentToken,
        "SELECT id, user_id, name, created_at, expires_at FROM agent_access_tokens
        WHERE user_id = $1 ORDER BY id DESC",
        user_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_token_user(db: &Db, digest: &str, now: DateTime<Utc>) -> Result<Option<Uuid>> {
    let query = query_scalar!(
        "SELECT user_id FROM agent_access_tokens WHERE digest = $1 AND expires_at > $2",
        digest,
        now
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn create_token(db: &Db, token: &AgentToken, digest: &str) -> Result {
    let query = query!(
        "INSERT INTO agent_access_tokens (id, user_id, name, digest, created_at, expires_at)
        VALUES ($1, $2, $3, $4, $5, $6)",
        token.id,
        token.user_id,
        token.name,
        digest,
        token.created_at,
        token.expires_at
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_token(db: &Db, user_id: Uuid, token_id: Uuid) -> Result<bool> {
    let query = query!("DELETE FROM agent_access_tokens WHERE id = $1 AND user_id = $2", token_id, user_id);
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn exists_pending_approval(db: &Db, message_id: Uuid, now: DateTime<Utc>) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT FROM events JOIN tool_approvals ON tool_approvals.request_id = events.id
            WHERE events.type = $2 AND events.causation_id = $1
                AND tool_approvals.approved IS NULL AND tool_approvals.expires_at > $3
        ) AS "exists!""#,
        message_id,
        BotTurnRequested::NAME,
        now
    );
    Ok(query.fetch_one(db).await?)
}
