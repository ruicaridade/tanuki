use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{query, query_as, query_scalar};
use tanuki::Result;
use tanuki::clock::utc_now;
use tanuki::db::{Db, storable_json};
use tanuki::event::{Occurrence, Payload};
use tanuki::schema::hook::{ArchivedEvent, HookRun};
use uuid::Uuid;

pub struct EventRecord {
    pub kind: String,
    pub payload: Json<Payload>,
}

pub struct PendingHook {
    pub event_id: Uuid,
    pub hook: String,
    pub correlation_id: Uuid,
    pub queue: String,
    pub partition: Option<String>,
    pub operation_id: Option<Uuid>,
    pub failure_id: Option<Uuid>,
}

pub async fn create_event(db: &Db, event: &Occurrence) -> Result<bool> {
    let key = event.dedupe_key();
    let claimed =
        query!("INSERT INTO event_keys (key) VALUES ($1) ON CONFLICT DO NOTHING", key).execute(db).await?;

    if claimed.rows_affected() == 0 {
        return Ok(false);
    }

    let envelope = &event.envelope;
    let created = query!(
        "INSERT INTO events (
            id, type, key, payload, occurred_at, causation_id, correlation_id, trace_parent, hops, created_at
        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        ON CONFLICT (key) DO NOTHING",
        envelope.id,
        event.name(),
        key,
        storable_json(event.payload()?.into()),
        envelope.occurred_at,
        envelope.causation_id,
        envelope.chain_id(),
        envelope.trace_parent,
        envelope.hops.cast_signed(),
        utc_now()
    )
    .execute(db)
    .await?;
    Ok(created.rows_affected() > 0)
}

pub async fn find_event(db: &Db, event_id: Uuid) -> Result<Option<EventRecord>> {
    let query = query_as!(
        EventRecord,
        r#"SELECT type AS kind, payload AS "payload: _" FROM events WHERE id = $1"#,
        event_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_event_for_update(db: &Db, event_id: Uuid) -> Result<Option<Uuid>> {
    let query = query_scalar!("SELECT id FROM events WHERE id = $1 FOR NO KEY UPDATE", event_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_event_for_key(db: &Db, key: &str) -> Result<Option<EventRecord>> {
    let query = query_as!(
        EventRecord,
        r#"SELECT type AS kind, payload AS "payload: _" FROM events WHERE key = $1"#,
        key
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn exists_caused_event(db: &Db, causation_id: Uuid, event_types: &[&str]) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM events WHERE causation_id = $1 AND type = ANY($2)) AS "exists!""#,
        causation_id,
        event_types as &[&str]
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_caused_events(db: &Db, causation_id: Uuid, event_type: &str) -> Result<Vec<EventRecord>> {
    let query = query_as!(
        EventRecord,
        r#"SELECT type AS kind, payload AS "payload: _" FROM events
        WHERE causation_id = $1 AND type = $2 ORDER BY occurred_at, id"#,
        causation_id,
        event_type
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_correlated_events(
    db: &Db,
    correlation_id: Uuid,
    event_type: &str,
) -> Result<Vec<EventRecord>> {
    let query = query_as!(
        EventRecord,
        r#"SELECT type AS kind, payload AS "payload: _" FROM events
        WHERE correlation_id = $1 AND type = $2 ORDER BY occurred_at, id"#,
        correlation_id,
        event_type
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_chain_events(
    db: &Db,
    correlation_ids: &[Uuid],
    event_types: &[&str],
) -> Result<Vec<EventRecord>> {
    let query = query_as!(
        EventRecord,
        r#"SELECT type AS kind, payload AS "payload: _" FROM events
        WHERE correlation_id = ANY($1) AND type = ANY($2) ORDER BY occurred_at, id"#,
        correlation_ids,
        event_types as _
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn count_other_causes(
    db: &Db,
    correlation_id: Uuid,
    event_type: &str,
    causation_id: Uuid,
) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT count(DISTINCT causation_id) AS "count!" FROM events
        WHERE correlation_id = $1 AND type = $2 AND causation_id <> $3"#,
        correlation_id,
        event_type,
        causation_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn find_turn_outcome(
    db: &Db,
    origin_event_id: Uuid,
    event_types: &[&str],
) -> Result<Option<EventRecord>> {
    let query = query_as!(
        EventRecord,
        r#"SELECT type AS kind, payload AS "payload: _" FROM events
        WHERE correlation_id = $1 AND type = ANY($2) AND payload ->> 'origin_event_id' = $1::uuid::text
        ORDER BY occurred_at DESC, id DESC LIMIT 1"#,
        origin_event_id,
        event_types as &[&str]
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn exists_bot_turn(
    db: &Db,
    event_type: &str,
    bot_id: Uuid,
    conversation_key: &str,
) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM events
            WHERE type = $1 AND payload ->> 'bot_id' = $2 AND payload ->> 'conversation_key' = $3
        ) AS "exists!""#,
        event_type,
        bot_id.to_string(),
        conversation_key
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn find_last_bot_turn(
    db: &Db,
    event_type: &str,
    bot_id: Uuid,
    conversation_key: &str,
) -> Result<Option<EventRecord>> {
    let query = query_as!(
        EventRecord,
        r#"SELECT type AS kind, payload AS "payload: _" FROM events
        WHERE type = $1 AND payload ->> 'bot_id' = $2 AND payload ->> 'conversation_key' = $3
        ORDER BY occurred_at DESC, id DESC LIMIT 1"#,
        event_type,
        bot_id.to_string(),
        conversation_key
    );
    Ok(query.fetch_optional(db).await?)
}

pub struct PendingTurns<'a> {
    pub event_type: &'a str,
    pub outcome_types: &'a [&'a str],
    pub bot_id: Uuid,
    pub conversation_key: &'a str,
    pub after: Option<(DateTime<Utc>, Uuid)>,
}

pub async fn list_pending_bot_turns(db: &Db, pending: PendingTurns<'_>) -> Result<Vec<EventRecord>> {
    let query = query_as!(
        EventRecord,
        r#"SELECT type AS kind, payload AS "payload: _" FROM events
        WHERE type = $1 AND payload ->> 'bot_id' = $2 AND payload ->> 'conversation_key' = $3
            AND ($4::timestamptz IS NULL OR (occurred_at, id) > ($4, $5::uuid))
            AND NOT EXISTS (
                SELECT 1 FROM events AS outcome
                WHERE outcome.causation_id = events.id AND outcome.type = ANY($6)
            )
        ORDER BY occurred_at, id"#,
        pending.event_type,
        pending.bot_id.to_string(),
        pending.conversation_key,
        pending.after.map(|(at, _)| at),
        pending.after.map(|(_, id)| id),
        pending.outcome_types as &[&str]
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_conversation_bots(
    db: &Db,
    event_type: &str,
    bot_ids: &[String],
    conversation_key: &str,
) -> Result<Vec<String>> {
    let query = query_scalar!(
        r#"SELECT DISTINCT payload ->> 'bot_id' AS "bot_id!" FROM events
        WHERE type = $1 AND payload ->> 'bot_id' = ANY($2) AND payload ->> 'conversation_key' = $3"#,
        event_type,
        bot_ids,
        conversation_key
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_archivable_events(
    db: &Db,
    before: DateTime<Utc>,
    limit: i64,
) -> Result<Vec<ArchivedEvent>> {
    let query = query_as!(
        ArchivedEvent,
        r#"SELECT id, type AS kind, key, occurred_at, causation_id, correlation_id, hops,
            payload::text AS "payload!"
        FROM events
        WHERE occurred_at < $1 AND NOT EXISTS (
            SELECT 1 FROM event_reactions WHERE event_reactions.correlation_id = events.correlation_id
        )
        ORDER BY occurred_at, id LIMIT $2 FOR UPDATE SKIP LOCKED"#,
        before,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn delete_events(db: &Db, event_ids: &[Uuid]) -> Result {
    query!("DELETE FROM events WHERE id = ANY($1)", event_ids).execute(db).await?;
    Ok(())
}

pub async fn create_pending_hooks(db: &Db, event_id: Uuid, correlation_id: Uuid, runs: &[HookRun]) -> Result {
    for run in runs {
        query!(
            "INSERT INTO event_reactions (event_id, hook, correlation_id, queue, partition)
            VALUES ($1, $2, $3, $4, $5)",
            event_id,
            run.hook,
            correlation_id,
            run.queue,
            run.partition
        )
        .execute(db)
        .await?;
    }

    Ok(())
}

pub async fn find_pending_hook(db: &Db, event_id: Uuid, hook: &str) -> Result<Option<PendingHook>> {
    let query = query_as!(
        PendingHook,
        "SELECT event_id, hook, correlation_id, queue, partition, operation_id, failure_id
        FROM event_reactions WHERE event_id = $1 AND hook = $2",
        event_id,
        hook
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn count_waiting_turns(db: &Db, before: Uuid, actor_id: &str) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT count(*) AS "count!" FROM event_reactions AS reaction
        JOIN events AS request ON request.id = reaction.event_id
        WHERE reaction.hook = 'turns.run_turn' AND reaction.failure_id IS NULL AND reaction.event_id < $1
            AND request.payload ->> 'actor_id' = $2"#,
        before,
        actor_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn find_failed_hook(db: &Db, failure_id: Uuid) -> Result<Option<PendingHook>> {
    let query = query_as!(
        PendingHook,
        "SELECT event_id, hook, correlation_id, queue, partition, operation_id, failure_id
        FROM event_reactions WHERE failure_id = $1 FOR UPDATE",
        failure_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_failed_hooks(db: &Db, before: Option<Uuid>, limit: i64) -> Result<Vec<EventRecord>> {
    let query = query_as!(
        EventRecord,
        r#"SELECT events.type AS kind, events.payload AS "payload: _"
        FROM events JOIN event_reactions ON event_reactions.failure_id = events.id
        WHERE $1::uuid IS NULL OR events.id < $1
        ORDER BY events.id DESC LIMIT $2"#,
        before,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_pending_partitions(db: &Db, queue: &str, partitions: &[String]) -> Result<Vec<String>> {
    let query = query_scalar!(
        r#"SELECT DISTINCT partition AS "partition!" FROM event_reactions
        WHERE queue = $1 AND partition = ANY($2) AND failure_id IS NULL"#,
        queue,
        partitions
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn reserve_pending_hook(db: &Db, event_id: Uuid, hook: &str, operation_id: Uuid) -> Result<bool> {
    let reserved = query!(
        "UPDATE event_reactions SET operation_id = $3
        WHERE event_id = $1 AND hook = $2 AND operation_id IS NULL",
        event_id,
        hook,
        operation_id
    )
    .execute(db)
    .await?;
    Ok(reserved.rows_affected() > 0)
}

pub async fn release_pending_hook(db: &Db, event_id: Uuid, hook: &str) -> Result {
    query!(
        "UPDATE event_reactions SET operation_id = NULL WHERE event_id = $1 AND hook = $2",
        event_id,
        hook
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn update_pending_hook_failure(
    db: &Db,
    event_id: Uuid,
    hook: &str,
    failure_id: Option<Uuid>,
) -> Result {
    query!(
        "UPDATE event_reactions SET failure_id = $3 WHERE event_id = $1 AND hook = $2",
        event_id,
        hook,
        failure_id
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn delete_pending_hook(db: &Db, event_id: Uuid, hook: &str) -> Result {
    query!("DELETE FROM event_reactions WHERE event_id = $1 AND hook = $2", event_id, hook)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn delete_abandoned_failures(db: &Db, before: DateTime<Utc>) -> Result {
    query!(
        "DELETE FROM event_reactions USING events
        WHERE events.id = event_reactions.failure_id AND events.occurred_at < $1",
        before
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn delete_spent_event_keys(db: &Db, before: DateTime<Utc>) -> Result {
    query!(
        "DELETE FROM event_keys
        WHERE created_at < $1 AND NOT EXISTS (SELECT 1 FROM events WHERE events.key = event_keys.key)",
        before
    )
    .execute(db)
    .await?;
    Ok(())
}
