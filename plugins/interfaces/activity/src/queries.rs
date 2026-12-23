use sqlx::types::Json;
use sqlx::{query, query_as};
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::prelude::*;
use tanuki::protocol::TurnUsage;

use crate::models::TurnScope;
use crate::schema::{EventListItem, TurnListItem, UsageListItem};

pub async fn list_events(
    db: &Db,
    bot_ids: &[String],
    event_types: &[String],
    before: Option<Uuid>,
    limit: i64,
) -> Result<Vec<EventListItem>> {
    let query = query_as!(
        EventListItem,
        r#"SELECT id, (payload ->> 'bot_id')::uuid AS "bot_id!", type AS event_type, occurred_at, correlation_id
        FROM events
        WHERE payload ->> 'bot_id' = ANY($1) AND type = ANY($2) AND ($3::uuid IS NULL OR id < $3)
        ORDER BY id DESC LIMIT $4"#,
        bot_ids,
        event_types,
        before,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_usage(db: &Db, scope: &TurnScope) -> Result<Vec<UsageListItem>> {
    let query = query_as!(
        UsageListItem,
        r#"WITH turns AS (
            SELECT request.payload ->> 'bot_id' AS bot_id,
                (completed.payload #>> '{usage,input_tokens}')::bigint AS input_tokens,
                (completed.payload #>> '{usage,output_tokens}')::bigint AS output_tokens,
                (completed.payload #>> '{usage,cost_usd}')::numeric AS cost_usd
            FROM events AS request
            JOIN events AS completed ON completed.causation_id = request.id AND completed.type = $1
            WHERE request.type = $2
                AND request.payload ->> 'bot_id' = ANY($3)
                AND (
                    request.payload ->> 'memory_actor_id' = $4 AND NOT EXISTS (
                        SELECT FROM narrowed_conversations
                        WHERE starts_with(request.payload ->> 'conversation_key', prefix)
                    )
                    OR request.payload ->> 'bot_id' = ANY($5)
                )
                AND ($6::timestamptz IS NULL OR request.occurred_at >= $6)
        )
        SELECT bot_id::uuid AS bot_id,
            count(*) AS "turns!",
            count(input_tokens) AS "metered!",
            count(cost_usd) AS "priced!",
            coalesce(sum(input_tokens), 0)::bigint AS "input_tokens!",
            coalesce(sum(output_tokens), 0)::bigint AS "output_tokens!",
            sum(cost_usd) AS cost_usd
        FROM turns
        GROUP BY ROLLUP (bot_id)
        ORDER BY grouping(bot_id) DESC, sum(cost_usd) DESC NULLS LAST, bot_id"#,
        BotTurnCompleted::NAME,
        BotTurnRequested::NAME,
        &scope.bot_ids,
        PUBLIC_MEMORY_ACTOR,
        &scope.editable,
        scope.since
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_turns(
    db: &Db,
    scope: &TurnScope,
    outcomes: &[String],
    before: Option<Uuid>,
    limit: i64,
) -> Result<Vec<TurnListItem>> {
    let query = query!(
        r#"SELECT request.id,
            (request.payload ->> 'bot_id')::uuid AS "bot_id!",
            coalesce(request.payload ->> 'origin_plugin', 'api') AS "source!",
            request.occurred_at,
            outcome.occurred_at AS "completed_at?",
            outcome.type AS "outcome?",
            CASE
                WHEN shown.automation THEN request.payload ->> 'instruction'
                WHEN shown.public THEN origin.payload ->> 'text'
            END AS prompt,
            coalesce(origin.payload ->> 'trigger_type', origin.type, 'event') AS "trigger!",
            NOT (shown.public OR shown.automation) AS "private!",
            nullif(outcome.payload -> 'usage', 'null') AS "usage?: Json<TurnUsage>",
            request.correlation_id,
            (request.payload ->> 'origin_event_id')::uuid AS "origin_id!",
            (request.payload ->> 'subscription_id')::uuid AS subscription_id
        FROM events AS request
        LEFT JOIN events AS outcome ON outcome.causation_id = request.id AND outcome.type = ANY($1)
        LEFT JOIN events AS origin ON origin.id = request.causation_id
        CROSS JOIN LATERAL (
            SELECT coalesce(request.payload ->> 'memory_actor_id' = $2, false) AND NOT EXISTS (
                    SELECT FROM narrowed_conversations
                    WHERE starts_with(request.payload ->> 'conversation_key', prefix)
                ) AS public,
                coalesce(
                    request.payload ->> 'origin_plugin' = ANY($3)
                    AND request.payload ->> 'bot_id' = ANY($4),
                    false
                ) AS automation
        ) AS shown
        WHERE request.type = $5
            AND request.payload ->> 'bot_id' = ANY($6)
            AND (shown.public OR request.payload ->> 'bot_id' = ANY($4))
            AND ($7::timestamptz IS NULL OR request.occurred_at >= $7)
            AND ($8::uuid IS NULL OR request.id < $8)
        ORDER BY request.id DESC LIMIT $9"#,
        outcomes,
        PUBLIC_MEMORY_ACTOR,
        &scope.automation_sources,
        &scope.editable,
        BotTurnRequested::NAME,
        &scope.bot_ids,
        scope.since,
        before,
        limit
    );
    let found = query.fetch_all(db).await?;

    let turns = found.into_iter().map(|turn| TurnListItem {
        id: turn.id,
        bot_id: turn.bot_id,
        source: turn.source,
        occurred_at: turn.occurred_at,
        completed_at: turn.completed_at,
        outcome: turn.outcome,
        prompt: turn.prompt,
        trigger: turn.trigger,
        private: turn.private,
        usage: turn.usage.map(|usage| usage.0),
        correlation_id: turn.correlation_id,
        origin_id: turn.origin_id,
        subscription_id: turn.subscription_id,
    });
    Ok(turns.collect())
}
