use serde_json::Value;
use sqlx::{query, query_as, query_scalar};
use tanuki::prelude::*;

use crate::models::{Fact, Message, Reaction, TeamEntry};
use crate::schema::{MemoryFilter, MemoryQuery, Speaker, TranscriptRead, TranscriptRole};

pub struct MessageCreate {
    pub position: i32,
    pub role: TranscriptRole,
    pub said_by: Option<Speaker>,
    pub text: String,
    pub message: Value,
    pub reply_to_request_id: Option<Uuid>,
    pub task: Option<TeamTurn>,
}

#[derive(Clone, Copy)]
pub struct TeamTurn {
    pub team_id: Uuid,
    pub task_id: Uuid,
}

pub struct Transcript<'a> {
    pub bot_id: Uuid,
    pub session_id: &'a str,
    pub memory_actor_id: &'a str,
    pub conversation_key: Option<&'a str>,
}

pub struct Recorded {
    pub count: i64,
    pub private_actor_id: Option<String>,
}

pub async fn create_message(db: &Db, transcript: &Transcript<'_>, message: MessageCreate) -> Result {
    let query = query!(
        "INSERT INTO memory_messages
            (id, session_id, bot_id, memory_actor_id, conversation_key, position, role, said_by, text, message,
            reply_to_request_id, team_id, task_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        Uuid::now_v7(),
        transcript.session_id,
        transcript.bot_id,
        transcript.memory_actor_id,
        transcript.conversation_key,
        message.position,
        message.role as _,
        message.said_by as _,
        message.text,
        message.message,
        message.reply_to_request_id,
        message.task.map(|task| task.team_id),
        message.task.map(|task| task.task_id)
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_public_conversations(db: &Db, prefix: &str, memory_actor_id: &str) -> Result {
    let query = query!(
        "UPDATE memory_messages SET memory_actor_id = $2
        WHERE memory_actor_id = 'public' AND starts_with(conversation_key, $1)",
        prefix,
        memory_actor_id
    );
    query.execute(db).await?;

    let query = query!(
        "UPDATE memory_facts SET memory_actor_id = $2
        WHERE memory_actor_id = 'public' AND starts_with(conversation_key, $1)",
        prefix,
        memory_actor_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_messages(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM memory_messages WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}

pub async fn delete_bot_facts(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM memory_facts WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}

pub async fn create_reaction(db: &Db, reaction: &On<dyn ReplyReaction>) -> Result {
    let query = query!(
        "INSERT INTO memory_reactions (id, message_id, actor_id, emoji, added, occurred_at)
        SELECT $1, id, $2, $3, $4, $5 FROM memory_messages
        WHERE bot_id = $6 AND reply_to_request_id = $7
        ON CONFLICT (id) DO NOTHING",
        reaction.id(),
        reaction.actor_id(),
        reaction.emoji(),
        reaction.added(),
        reaction.occurred_at(),
        reaction.bot_id(),
        reaction.request_id()
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn get_recorded(db: &Db, session_id: &str) -> Result<Recorded> {
    let query = query_as!(
        Recorded,
        r#"SELECT count(*) AS "count!",
            max(memory_actor_id) FILTER (WHERE memory_actor_id <> 'public') AS private_actor_id
        FROM memory_messages WHERE session_id = $1"#,
        session_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn count_messages(db: &Db, bot_id: Uuid, actors: &[String], session_id: &str) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT count(*) AS "count!" FROM memory_messages
        WHERE bot_id = $1 AND memory_actor_id = ANY($2) AND session_id = $3"#,
        bot_id,
        actors,
        session_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_messages(
    db: &Db,
    bot_id: Uuid,
    actors: &[String],
    target: &TranscriptRead,
) -> Result<Vec<Message>> {
    let query = query_as!(
        Message,
        r#"SELECT id, session_id, position, role AS "role: _", said_by AS "said_by: _", text, created_at
        FROM memory_messages
        WHERE bot_id = $1 AND memory_actor_id = ANY($2) AND session_id = $3 AND position >= $4
        ORDER BY position LIMIT $5"#,
        bot_id,
        actors,
        target.conversation_id.as_str(),
        target.start,
        target.count
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_recent_messages(
    db: &Db,
    bot_id: Uuid,
    actors: &[String],
    filter: &MemoryFilter,
    limit: i64,
) -> Result<Vec<Message>> {
    let query = query_as!(
        Message,
        r#"SELECT id, session_id, position, role AS "role: _", said_by AS "said_by: _", text, created_at
        FROM memory_messages
        WHERE bot_id = $1 AND memory_actor_id = ANY($2) AND text <> ''
            AND ($3 = '' OR search @@ websearch_to_tsquery('english', $3))
            AND ($4::text IS NULL OR session_id = $4)
            AND ($5::uuid IS NULL OR id < $5)
        ORDER BY id DESC LIMIT $6"#,
        bot_id,
        actors,
        filter.search,
        filter.conversation,
        filter.before,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_matches(
    db: &Db,
    bot_id: Uuid,
    actors: &[String],
    words: &str,
    limit: i64,
) -> Result<Vec<Message>> {
    let query = query_as!(
        Message,
        r#"SELECT id, session_id, position, role AS "role: _", said_by AS "said_by: _", created_at,
            ts_headline(
                'english', text, terms,
                'MaxFragments=2, MaxWords=30, MinWords=12, FragmentDelimiter='' … '', StartSel=**, StopSel=**'
            ) AS "text!"
        FROM memory_messages, websearch_to_tsquery('english', $3) AS terms
        WHERE bot_id = $1 AND memory_actor_id = ANY($2) AND id IN (
            SELECT id FROM memory_messages WHERE search @@ websearch_to_tsquery('english', $3)
            UNION ALL
            SELECT message_id FROM memory_reactions WHERE emoji = trim(BOTH ':' FROM $3)
        )
        ORDER BY ts_rank(search, terms) DESC, created_at DESC LIMIT $4"#,
        bot_id,
        actors,
        words,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_team_entries(
    db: &Db,
    team_ids: &[Uuid],
    bot_ids: &[Uuid],
    actors: &[String],
    words: Option<&str>,
    limit: i64,
) -> Result<Vec<TeamEntry>> {
    let query = query_as!(
        TeamEntry,
        r#"SELECT asked.team_id AS "team_id!", asked.bot_id, asked.text AS asked, answered.text AS answered,
            answered.created_at
        FROM (
            SELECT DISTINCT ON (task_id) task_id, team_id, bot_id, text, search FROM memory_messages
            WHERE team_id = ANY($1) AND bot_id = ANY($2) AND memory_actor_id = ANY($3)
            ORDER BY task_id, id
        ) AS asked
        CROSS JOIN LATERAL (
            SELECT id, text, search, created_at FROM memory_messages
            WHERE task_id = asked.task_id AND memory_actor_id = ANY($3) AND reply_to_request_id IS NOT NULL
            ORDER BY id DESC LIMIT 1
        ) AS answered
        CROSS JOIN websearch_to_tsquery('english', coalesce($4, '')) AS terms
        WHERE $4::text IS NULL OR (asked.search || answered.search) @@ terms
        ORDER BY ts_rank(asked.search || answered.search, terms) DESC, answered.id DESC LIMIT $5"#,
        team_ids,
        bot_ids,
        actors,
        words,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_reactions(db: &Db, message_ids: &[Uuid], limit: i64) -> Result<Vec<Reaction>> {
    let query = query_as!(
        Reaction,
        r#"SELECT recent.message_id AS "message_id!", recent.actor_id AS "actor_id!",
            recent.emoji AS "emoji!", recent.added AS "added!", recent.occurred_at AS "occurred_at!"
        FROM unnest($1::uuid[]) AS target(id)
        CROSS JOIN LATERAL (
            SELECT * FROM memory_reactions WHERE message_id = target.id
            ORDER BY occurred_at DESC, id DESC LIMIT $2
        ) AS recent
        ORDER BY recent.occurred_at, recent.id"#,
        message_ids,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn get_snapshot_size(
    db: &Db,
    bot_id: Uuid,
    actors: &[String],
    filter: &MemoryQuery,
) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT coalesce(sum(octet_length(text) + 200 * (1 + (
            SELECT count(*) FROM memory_reactions WHERE message_id = memory_messages.id
        ))), 0)::bigint AS "size!"
        FROM memory_messages
        WHERE bot_id = $1 AND memory_actor_id = ANY($2)
            AND ($3::text IS NULL OR session_id = $3)
            AND ($4::timestamptz IS NULL OR created_at >= $4)
            AND ($5::timestamptz IS NULL OR created_at < $5)"#,
        bot_id,
        actors,
        filter.conversation_id,
        filter.since,
        filter.before
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_snapshot_messages(
    db: &Db,
    bot_id: Uuid,
    actors: &[String],
    filter: &MemoryQuery,
) -> Result<Vec<Message>> {
    let query = query_as!(
        Message,
        r#"SELECT id, session_id, position, role AS "role: _", said_by AS "said_by: _", text, created_at
        FROM memory_messages
        WHERE bot_id = $1 AND memory_actor_id = ANY($2)
            AND ($3::text IS NULL OR session_id = $3)
            AND ($4::timestamptz IS NULL OR created_at >= $4)
            AND ($5::timestamptz IS NULL OR created_at < $5)"#,
        bot_id,
        actors,
        filter.conversation_id,
        filter.since,
        filter.before
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_snapshot_reactions(
    db: &Db,
    bot_id: Uuid,
    actors: &[String],
    filter: &MemoryQuery,
) -> Result<Vec<Reaction>> {
    let query = query_as!(
        Reaction,
        r#"SELECT reaction.message_id, reaction.actor_id, reaction.emoji, reaction.added,
            reaction.occurred_at
        FROM memory_reactions AS reaction
        JOIN memory_messages AS message ON message.id = reaction.message_id
        WHERE message.bot_id = $1 AND message.memory_actor_id = ANY($2)
            AND ($3::text IS NULL OR message.session_id = $3)
            AND ($4::timestamptz IS NULL OR message.created_at >= $4)
            AND ($5::timestamptz IS NULL OR message.created_at < $5)"#,
        bot_id,
        actors,
        filter.conversation_id,
        filter.since,
        filter.before
    );
    Ok(query.fetch_all(db).await?)
}

pub struct FactCreation<'a> {
    pub bot_id: Uuid,
    pub user_id: Uuid,
    pub memory_actor_id: &'a str,
    pub conversation_key: Option<&'a str>,
    pub text: &'a str,
}

pub async fn create_fact(db: &Db, fact: FactCreation<'_>) -> Result<Fact> {
    let query = query_as!(
        Fact,
        "INSERT INTO memory_facts (id, bot_id, user_id, memory_actor_id, conversation_key, text)
        VALUES ($1, $2, $3, $4, $5, $6) RETURNING id, text, created_at",
        Uuid::now_v7(),
        fact.bot_id,
        fact.user_id,
        fact.memory_actor_id,
        fact.conversation_key,
        fact.text
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn count_facts(db: &Db, bot_id: Uuid, user_id: Uuid, actors: &[String]) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT count(*) AS "count!" FROM memory_facts
        WHERE bot_id = $1 AND user_id = $2 AND memory_actor_id = ANY($3)"#,
        bot_id,
        user_id,
        actors
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_facts(
    db: &Db,
    bot_id: Uuid,
    user_id: Uuid,
    actors: &[String],
    words: Option<&str>,
) -> Result<Vec<Fact>> {
    let query = query_as!(
        Fact,
        "SELECT id, text, created_at FROM memory_facts
        WHERE bot_id = $1 AND user_id = $2 AND memory_actor_id = ANY($3)
            AND ($4::text IS NULL OR search @@ websearch_to_tsquery('english', $4))
        ORDER BY id DESC",
        bot_id,
        user_id,
        actors,
        words
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn delete_fact(
    db: &Db,
    bot_id: Uuid,
    user_id: Uuid,
    actors: &[String],
    fact_id: Uuid,
) -> Result<Option<Fact>> {
    let query = query_as!(
        Fact,
        "DELETE FROM memory_facts
        WHERE bot_id = $1 AND user_id = $2 AND memory_actor_id = ANY($3) AND id = $4
        RETURNING id, text, created_at",
        bot_id,
        user_id,
        actors,
        fact_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_own_facts(db: &Db, bot_id: Uuid, user_id: Uuid) -> Result<Vec<Fact>> {
    let query = query_as!(
        Fact,
        "SELECT id, text, created_at FROM memory_facts WHERE bot_id = $1 AND user_id = $2 ORDER BY id DESC",
        bot_id,
        user_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn delete_own_fact(db: &Db, bot_id: Uuid, user_id: Uuid, fact_id: Uuid) -> Result<bool> {
    let query = query!(
        "DELETE FROM memory_facts WHERE bot_id = $1 AND user_id = $2 AND id = $3",
        bot_id,
        user_id,
        fact_id
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}
