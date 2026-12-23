use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{query, query_as, query_scalar};
use tanuki::prelude::*;
use tanuki::protocol::TurnActivity;

use crate::models::{ChatThread, ThreadMessage};
use crate::schema::ThreadFilter;

pub async fn count_settled_threads(db: &Db, user_id: Uuid, bot_ids: &[Uuid]) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT count(*) AS "count!" FROM chat_threads
        WHERE user_id = $1 AND bot_id = ANY($2) AND archived"#,
        user_id,
        bot_ids
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_threads(
    db: &Db,
    user_id: Uuid,
    bot_ids: &[Uuid],
    filter: &ThreadFilter,
    limit: i64,
) -> Result<Vec<ChatThread>> {
    let query = query_as!(
        ChatThread,
        r#"SELECT id, user_id, bot_id, title, archived, status AS "status: _", last_message_id, updated_at,
            status = 'WORKING' AND EXISTS (
                SELECT 1 FROM events JOIN tool_approvals ON tool_approvals.request_id = events.id
                WHERE events.type = $6 AND events.causation_id = chat_threads.last_message_id
                    AND tool_approvals.approved IS NULL AND tool_approvals.expires_at > now()
            ) AS "awaiting_approval!"
        FROM chat_threads
        WHERE user_id = $1 AND bot_id = ANY($2) AND archived = $3
            AND ($4::uuid IS NULL OR last_message_id < $4)
            AND strpos(lower(title), lower($5)) > 0
        ORDER BY last_message_id DESC LIMIT $7"#,
        user_id,
        bot_ids,
        filter.archived,
        filter.before,
        filter.search,
        BotTurnRequested::NAME,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_thread(
    db: &Db,
    user_id: Uuid,
    bot_id: Uuid,
    thread_id: Uuid,
) -> Result<Option<ChatThread>> {
    let query = query_as!(
        ChatThread,
        r#"SELECT id, user_id, bot_id, title, archived, status AS "status: _", last_message_id, updated_at,
            status = 'WORKING' AND EXISTS (
                SELECT 1 FROM events JOIN tool_approvals ON tool_approvals.request_id = events.id
                WHERE events.type = $4 AND events.causation_id = chat_threads.last_message_id
                    AND tool_approvals.approved IS NULL AND tool_approvals.expires_at > now()
            ) AS "awaiting_approval!"
        FROM chat_threads WHERE user_id = $1 AND bot_id = $2 AND id = $3"#,
        user_id,
        bot_id,
        thread_id,
        BotTurnRequested::NAME
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_thread_for_update(
    db: &Db,
    user_id: Uuid,
    bot_id: Uuid,
    thread_id: Uuid,
) -> Result<Option<ChatThread>> {
    let own = query!(
        "SELECT id FROM chat_threads WHERE user_id = $1 AND bot_id = $2 AND id = $3 FOR UPDATE",
        user_id,
        bot_id,
        thread_id
    );
    own.fetch_optional(db).await?;
    find_thread(db, user_id, bot_id, thread_id).await
}

pub async fn create_thread(db: &Db, thread: &ChatThread) -> Result {
    let query = query!(
        "INSERT INTO chat_threads (id, user_id, bot_id, title, archived, status, last_message_id, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        thread.id,
        thread.user_id,
        thread.bot_id,
        thread.title,
        thread.archived,
        thread.status as _,
        thread.last_message_id,
        thread.updated_at
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_thread(db: &Db, thread: &ChatThread) -> Result {
    let query = query!(
        "UPDATE chat_threads
        SET title = $2, archived = $3, status = $4, last_message_id = $5, updated_at = $6
        WHERE id = $1",
        thread.id,
        thread.title,
        thread.archived,
        thread.status as _,
        thread.last_message_id,
        thread.updated_at
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_idle_threads(db: &Db, before: DateTime<Utc>, limit: i64) -> Result<Vec<ChatThread>> {
    let query = query_as!(
        ChatThread,
        r#"UPDATE chat_threads SET archived = true, status = 'IDLE'
        WHERE id IN (
            SELECT id FROM chat_threads
            WHERE archived IS FALSE AND updated_at <= $1 AND status IN ('IDLE', 'DONE', 'FAILED')
            ORDER BY updated_at LIMIT $2
            FOR UPDATE SKIP LOCKED
        )
        RETURNING id, user_id, bot_id, title, archived, status AS "status: _", last_message_id, updated_at,
            false AS "awaiting_approval!""#,
        before,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn delete_bot_threads(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM chat_threads WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}

pub async fn list_thread_messages(
    db: &Db,
    thread: &ChatThread,
    before: Option<Uuid>,
    limit: i64,
) -> Result<Vec<ThreadMessage>> {
    let query = query_as!(
        ThreadMessage,
        r#"SELECT message.id, message.occurred_at, message.payload ->> 'text' AS "text!",
            outcome.type AS "outcome?", outcome.payload ->> 'text' AS reply,
            coalesce(outcome.payload ->> 'reason' = $9 AND outcome.type = $10, false) AS "stopped!",
            CASE WHEN outcome.payload ->> 'text' IS NULL THEN progress.activity END
                AS "activity: Json<TurnActivity>"
        FROM events message
        JOIN events request ON request.type = $1 AND request.causation_id = message.id
        LEFT JOIN events outcome ON outcome.causation_id = request.id AND outcome.type = ANY($2)
        LEFT JOIN turn_activities progress ON progress.request_id = request.id
        WHERE message.type = $3
            AND message.payload ->> 'user_id' = $4
            AND message.payload ->> 'bot_id' = $5
            AND message.payload ->> 'session_id' = $6
            AND ($7::uuid IS NULL OR message.id < $7)
        ORDER BY message.id DESC LIMIT $8"#,
        BotTurnRequested::NAME,
        &TURN_OUTCOMES as _,
        ApiMessageReceived::NAME,
        thread.user_id.to_string(),
        thread.bot_id.to_string(),
        thread.id.simple().to_string(),
        before,
        limit,
        TurnSkipReason::Stopped.to_string(),
        BotTurnSkipped::NAME
    );
    Ok(query.fetch_all(db).await?)
}
