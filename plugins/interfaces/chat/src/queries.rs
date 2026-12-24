use chrono::{DateTime, Utc};
use sqlx::{query, query_as, query_scalar};
use tanuki::prelude::*;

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
                WHERE events.type = $6 AND events.correlation_id = chat_threads.last_message_id
                    AND (events.payload ->> 'origin_event_id' = chat_threads.last_message_id::text OR EXISTS (
                        SELECT 1 FROM bot_tasks JOIN bot_task_batches AS batch ON batch.id = bot_tasks.batch_id
                        WHERE bot_tasks.request_id = events.id
                            AND batch.origin_event_id = chat_threads.last_message_id
                    ))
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
                WHERE events.type = $4 AND events.correlation_id = chat_threads.last_message_id
                    AND (events.payload ->> 'origin_event_id' = chat_threads.last_message_id::text OR EXISTS (
                        SELECT 1 FROM bot_tasks JOIN bot_task_batches AS batch ON batch.id = bot_tasks.batch_id
                        WHERE bot_tasks.request_id = events.id
                            AND batch.origin_event_id = chat_threads.last_message_id
                    ))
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
            outcome.type AS "outcome?",
            CASE WHEN outcome.type = $10 THEN ARRAY(
                SELECT reply.payload ->> 'text' FROM events reply
                WHERE reply.correlation_id = message.id AND reply.type = $10
                    AND reply.payload ->> 'origin_event_id' = message.id::text
                ORDER BY reply.occurred_at, reply.id
            ) END AS "replies: Vec<String>",
            coalesce(outcome.payload ->> 'reason' = $8 AND outcome.type = $9, false) AS "stopped!"
        FROM events message
        LEFT JOIN LATERAL (
            SELECT ended.type, ended.payload FROM events ended
            WHERE ended.correlation_id = message.id AND ended.type = ANY($1)
                AND ended.payload ->> 'origin_event_id' = message.id::text
            ORDER BY ended.occurred_at DESC, ended.id DESC LIMIT 1
        ) outcome ON NOT EXISTS (
            SELECT 1 FROM bot_task_batches batch
            WHERE batch.origin_event_id = message.id AND (
                batch.finished_at IS NULL
                OR batch.follow_up_id IS NOT NULL AND NOT EXISTS (
                    SELECT 1 FROM events answer
                    WHERE answer.causation_id = batch.follow_up_id AND answer.type = ANY($1)
                )
            )
        )
        WHERE message.type = $2
            AND message.payload ->> 'user_id' = $3
            AND message.payload ->> 'bot_id' = $4
            AND message.payload ->> 'session_id' = $5
            AND ($6::uuid IS NULL OR message.id < $6)
        ORDER BY message.id DESC LIMIT $7"#,
        &TURN_OUTCOMES as _,
        ApiMessageReceived::NAME,
        thread.user_id.to_string(),
        thread.bot_id.to_string(),
        thread.id.simple().to_string(),
        before,
        limit,
        TurnSkipReason::Stopped.to_string(),
        BotTurnSkipped::NAME,
        BotTurnCompleted::NAME
    );
    Ok(query.fetch_all(db).await?)
}
