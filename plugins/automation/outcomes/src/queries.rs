use sqlx::{query, query_as, query_scalar};
use tanuki::event::Draft;
use tanuki::prelude::*;

use crate::events::{ExpectationCreated, ObservationRecorded};
use crate::models::{Expectation, Observation};
use crate::schema::OutcomeSearch;

const OBSERVATION_LIMIT: i64 = 10;

pub async fn create_expectation(
    db: &Db,
    event: &Draft<ExpectationCreated>,
    conversation_key: &str,
) -> Result<Expectation> {
    let created = &event.body;
    let query = query_as!(
        Expectation,
        "INSERT INTO outcome_expectations
            (id, bot_id, memory_actor_id, request_id, subject, expectation, evaluate_after, created_at,
            conversation_key)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id, request_id, subject, expectation, evaluate_after, created_at",
        event.envelope.id,
        created.bot_id,
        created.memory_actor_id,
        created.request_id,
        created.draft.subject.as_str(),
        created.draft.expectation.as_str(),
        created.draft.evaluate_after,
        event.envelope.occurred_at,
        conversation_key
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn create_observation(db: &Db, event: &Draft<ObservationRecorded>) -> Result<Observation> {
    let recorded = &event.body;
    let evidence: Vec<String> = recorded.draft.evidence.iter().cloned().map(String::from).collect();
    let query = query_as!(
        Observation,
        r#"INSERT INTO outcome_observations
            (id, outcome_id, source, source_id, result, observation, evidence, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id, outcome_id, source AS "source: _", source_id, result AS "result: _",
            observation, evidence, created_at"#,
        event.envelope.id,
        recorded.draft.outcome_id,
        recorded.source as _,
        recorded.source_id,
        recorded.draft.result as _,
        recorded.draft.observation.as_str(),
        &evidence,
        event.envelope.occurred_at
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_expectations(
    db: &Db,
    bot_id: Uuid,
    actors: &[String],
    search: &OutcomeSearch,
) -> Result<Vec<Expectation>> {
    let query = query_as!(
        Expectation,
        "SELECT id, request_id, subject, expectation, evaluate_after, created_at
        FROM outcome_expectations
        WHERE bot_id = $1 AND memory_actor_id = ANY($2)
            AND ($3::text IS NULL OR strpos(lower(subject), lower($3)) > 0)
            AND ($4::uuid IS NULL OR id = $4)
        ORDER BY created_at DESC LIMIT $5",
        bot_id,
        actors,
        search.subject.as_deref(),
        search.outcome_id,
        search.limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn exists_expectation(db: &Db, bot_id: Uuid, actor: &str, outcome_id: Uuid) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM outcome_expectations WHERE id = $1 AND bot_id = $2 AND memory_actor_id = $3
        ) AS "exists!""#,
        outcome_id,
        bot_id,
        actor
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_observations(db: &Db, outcome_ids: &[Uuid]) -> Result<Vec<Observation>> {
    let query = query_as!(
        Observation,
        r#"SELECT recent.id AS "id!", recent.outcome_id AS "outcome_id!", recent.source AS "source!: _",
            recent.source_id AS "source_id!", recent.result AS "result!: _",
            recent.observation AS "observation!", recent.evidence AS "evidence!",
            recent.created_at AS "created_at!"
        FROM unnest($1::uuid[]) AS target(id)
        CROSS JOIN LATERAL (
            SELECT * FROM outcome_observations WHERE outcome_id = target.id
            ORDER BY created_at DESC, id DESC LIMIT $2
        ) AS recent
        ORDER BY recent.created_at DESC, recent.id DESC"#,
        outcome_ids,
        OBSERVATION_LIMIT
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_reply_expectations(db: &Db, bot_id: Uuid, request_id: Uuid) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        "SELECT id FROM outcome_expectations WHERE bot_id = $1 AND request_id = $2",
        bot_id,
        request_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn update_public_expectations(db: &Db, prefix: &str, memory_actor_id: &str) -> Result {
    let query = query!(
        "UPDATE outcome_expectations SET memory_actor_id = $2
        WHERE memory_actor_id = 'public' AND starts_with(conversation_key, $1)",
        prefix,
        memory_actor_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_expectations(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM outcome_expectations WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}
