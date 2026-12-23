use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{query, query_as, query_scalar};
use tanuki::prelude::*;
use tanuki::protocol::TurnActivity;

use crate::models::{AgentToken, TokenOwner};

pub async fn count_tokens(db: &Db, user_id: Uuid) -> Result<i64> {
    let query =
        query_scalar!(r#"SELECT count(*) AS "count!" FROM agent_access_tokens WHERE user_id = $1"#, user_id);
    Ok(query.fetch_one(db).await?)
}

pub async fn list_tokens(db: &Db, user_id: Uuid) -> Result<Vec<AgentToken>> {
    let query = query_as!(
        AgentToken,
        "SELECT id, user_id, name, can_approve, created_at, expires_at FROM agent_access_tokens
        WHERE user_id = $1 ORDER BY id DESC",
        user_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_token_owner(db: &Db, digest: &str, now: DateTime<Utc>) -> Result<Option<TokenOwner>> {
    let query = query_as!(
        TokenOwner,
        "SELECT user_id, can_approve FROM agent_access_tokens WHERE digest = $1 AND expires_at > $2",
        digest,
        now
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn create_token(db: &Db, token: &AgentToken, digest: &str) -> Result {
    let query = query!(
        "INSERT INTO agent_access_tokens (id, user_id, name, digest, can_approve, created_at, expires_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7)",
        token.id,
        token.user_id,
        token.name,
        digest,
        token.can_approve,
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

pub async fn find_waiting_request(db: &Db, message_id: Uuid, now: DateTime<Utc>) -> Result<Option<Uuid>> {
    let query = query_scalar!(
        "SELECT events.id FROM events JOIN tool_approvals ON tool_approvals.request_id = events.id
        WHERE events.type = $2 AND events.causation_id = $1
            AND tool_approvals.approved IS NULL AND tool_approvals.expires_at > $3
        LIMIT 1",
        message_id,
        BotTurnRequested::NAME,
        now
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_progress(db: &Db, message_id: Uuid) -> Result<Option<TurnActivity>> {
    let query = query_scalar!(
        r#"SELECT turn_activities.activity AS "activity: Json<TurnActivity>"
        FROM events JOIN turn_activities ON turn_activities.request_id = events.id
        WHERE events.type = $2 AND events.causation_id = $1
        LIMIT 1"#,
        message_id,
        BotTurnRequested::NAME
    );
    Ok(query.fetch_optional(db).await?.map(|activity| activity.0))
}
