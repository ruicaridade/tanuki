use chrono::{DateTime, Utc};
use sqlx::{query, query_as, query_scalar};
use tanuki::prelude::*;

use crate::models::{ChatThread, Place, ThreadMessage};

pub async fn find_thread(db: &Db, place: &Place) -> Result<Option<ChatThread>> {
    let query = query_as!(
        ChatThread,
        r#"SELECT thread.id, bot_id, team_id, user_id, title, status AS "status: _", last_message_id,
            updated_at, session.id AS session_id, session.started_at AS session_started_at
        FROM chat_threads AS thread
        JOIN LATERAL (
            SELECT id, started_at FROM chat_sessions WHERE thread_id = thread.id
            ORDER BY started_at DESC, id DESC LIMIT 1
        ) AS session ON true
        WHERE NOT previous AND bot_id = $1 AND team_id IS NOT DISTINCT FROM $2
            AND user_id IS NOT DISTINCT FROM $3"#,
        place.bot_id,
        place.team_id,
        place.user_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_thread_for_update(db: &Db, place: &Place) -> Result<Option<ChatThread>> {
    let locked = query_scalar!(
        "SELECT id FROM chat_threads
        WHERE NOT previous AND bot_id = $1 AND team_id IS NOT DISTINCT FROM $2
            AND user_id IS NOT DISTINCT FROM $3
        FOR UPDATE",
        place.bot_id,
        place.team_id,
        place.user_id
    );
    locked.fetch_optional(db).await?;
    find_thread(db, place).await
}

pub async fn find_session_thread(db: &Db, bot_id: Uuid, session_id: Uuid) -> Result<Option<ChatThread>> {
    let query = query_as!(
        ChatThread,
        r#"SELECT thread.id, bot_id, team_id, user_id, title, status AS "status: _", last_message_id,
            updated_at, session.id AS session_id, session.started_at AS session_started_at
        FROM chat_sessions AS session JOIN chat_threads AS thread ON thread.id = session.thread_id
        WHERE session.id = $2 AND bot_id = $1"#,
        bot_id,
        session_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_session_thread_for_update(
    db: &Db,
    bot_id: Uuid,
    session_id: Uuid,
) -> Result<Option<ChatThread>> {
    let locked = query_scalar!(
        "SELECT id FROM chat_threads
        WHERE bot_id = $1 AND id = (SELECT thread_id FROM chat_sessions WHERE id = $2)
        FOR UPDATE",
        bot_id,
        session_id
    );
    locked.fetch_optional(db).await?;
    find_session_thread(db, bot_id, session_id).await
}

pub async fn find_previous_thread(
    db: &Db,
    user_id: Uuid,
    bot_id: Uuid,
    thread_id: Uuid,
) -> Result<Option<ChatThread>> {
    let query = query_as!(
        ChatThread,
        r#"SELECT thread.id, bot_id, team_id, user_id, title, status AS "status: _", last_message_id,
            updated_at, session.id AS session_id, session.started_at AS session_started_at
        FROM chat_threads AS thread JOIN chat_sessions AS session ON session.thread_id = thread.id
        WHERE previous AND user_id = $1 AND bot_id = $2 AND thread.id = $3"#,
        user_id,
        bot_id,
        thread_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_previous_threads(
    db: &Db,
    user_id: Uuid,
    bot_id: Uuid,
    before: Option<Uuid>,
    limit: i64,
) -> Result<Vec<ChatThread>> {
    let query = query_as!(
        ChatThread,
        r#"SELECT thread.id, bot_id, team_id, user_id, title, status AS "status: _", last_message_id,
            updated_at, session.id AS session_id, session.started_at AS session_started_at
        FROM chat_threads AS thread JOIN chat_sessions AS session ON session.thread_id = thread.id
        WHERE previous AND user_id = $1 AND bot_id = $2 AND ($3::uuid IS NULL OR last_message_id < $3)
        ORDER BY last_message_id DESC LIMIT $4"#,
        user_id,
        bot_id,
        before,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn create_thread(db: &Db, place: &Place, now: DateTime<Utc>) -> Result<Option<Uuid>> {
    let query = query_scalar!(
        "INSERT INTO chat_threads (id, bot_id, team_id, user_id, previous, status, updated_at)
        VALUES ($1, $2, $3, $4, false, 'IDLE', $5)
        ON CONFLICT DO NOTHING RETURNING id",
        Uuid::now_v7(),
        place.bot_id,
        place.team_id,
        place.user_id,
        now
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_thread(db: &Db, thread: &ChatThread) -> Result {
    let query = query!(
        "UPDATE chat_threads SET status = $2, last_message_id = $3, updated_at = $4 WHERE id = $1",
        thread.id,
        thread.status as _,
        thread.last_message_id,
        thread.updated_at
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_bot_threads(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM chat_threads WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}

pub async fn delete_team_threads(db: &Db, team_id: Uuid) -> Result {
    query!("DELETE FROM chat_threads WHERE team_id = $1", team_id).execute(db).await?;
    Ok(())
}

pub async fn create_session(db: &Db, thread_id: Uuid, now: DateTime<Utc>) -> Result<Uuid> {
    let query = query_scalar!(
        "INSERT INTO chat_sessions (id, thread_id, started_at) VALUES ($1, $2, $3) RETURNING id",
        Uuid::now_v7(),
        thread_id,
        now
    );
    Ok(query.fetch_one(db).await?)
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
            (message.payload ->> 'session_id')::uuid AS "session_id!",
            (message.payload ->> 'user_id')::uuid AS "user_id!", users.email AS "person?",
            outcome.type AS "outcome?",
            CASE WHEN outcome.type = $11 THEN outcome.payload ->> 'reason' END AS failure,
            coalesce(outcome.payload ->> 'reason' = $9 AND outcome.type = $10, false) AS "stopped!",
            (outcome.payload ->> 'answered_by')::uuid AS answered_by
        FROM events message
        LEFT JOIN users ON users.id = (message.payload ->> 'user_id')::uuid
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
        WHERE message.type = $2 AND message.payload ->> 'bot_id' = $3
            AND ($4::text IS NULL OR message.payload ->> 'user_id' = $4)
            AND coalesce(message.payload ->> 'audience', 'private') = $5
            AND message.payload ->> 'session_id' IN (
                SELECT replace(id::text, '-', '') FROM chat_sessions WHERE thread_id = $6
            )
            AND ($7::uuid IS NULL OR message.id < $7)
        ORDER BY message.id DESC LIMIT $8"#,
        &TURN_OUTCOMES as _,
        ApiMessageReceived::NAME,
        thread.bot_id.to_string(),
        thread.user_id.map(|user_id| user_id.to_string()),
        thread.audience().to_string(),
        thread.id,
        before,
        limit,
        TurnSkipReason::Stopped.to_string(),
        BotTurnSkipped::NAME,
        BotTurnFailed::NAME
    );
    Ok(query.fetch_all(db).await?)
}
