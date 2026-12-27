use std::collections::HashSet;

use sqlx::types::Json;
use sqlx::{query, query_as, query_scalar};
use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::queries::subscription as subscriptions;

use crate::events::{NotificationDelivered, StepCompleted, StepReady};
use crate::models::{
    Notification, OwnedSubscription, RevisionSummary, WorkflowDefinition, WorkflowRevision, WorkflowState,
};
use crate::schema::{StateUpdate, SubscriptionDraft, WorkflowMetadata};

pub async fn list_live_subscriptions(
    db: &Db,
    bot_ids: &[Uuid],
    hidden_types: &[String],
) -> Result<Vec<Subscription>> {
    let query = query_as!(
        Subscription,
        r#"SELECT id, bot_id, event_type, filter AS "filter: _", instruction, delivery AS "delivery: _",
                origin AS "origin: _", created_by, created_by_user_id, expires_at, home AS "home: _", created_at
        FROM subscriptions
        WHERE bot_id = ANY($1) AND event_type <> ALL($2)
        ORDER BY created_at DESC, id DESC"#,
        bot_ids,
        hidden_types
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_locked_subscription(db: &Db, subscription_id: Uuid) -> Result<Option<Subscription>> {
    let lock = query_scalar!("SELECT id FROM subscriptions WHERE id = $1 FOR UPDATE", subscription_id);

    match lock.fetch_optional(db).await? {
        Some(id) => subscriptions::find_subscription(db, id).await,
        None => Ok(None),
    }
}

pub async fn list_step_subscriptions(db: &Db, workflow_id: Uuid) -> Result<Vec<OwnedSubscription>> {
    let query = query_as!(
        OwnedSubscription,
        "SELECT id, bot_id FROM subscriptions
        WHERE event_type = $1 AND starts_with(filter -> 'conditions' -> 0 ->> 'value', $2::uuid || ':')",
        StepReady::NAME,
        workflow_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_dependent_subscriptions(db: &Db, bot_id: Uuid) -> Result<Vec<OwnedSubscription>> {
    let query = query_as!(
        OwnedSubscription,
        "SELECT subscriptions.id, subscriptions.bot_id FROM subscriptions
        JOIN workflow_definitions AS definitions ON definitions.subscription_id = subscriptions.id
        WHERE definitions.bot_id <> $1 AND definitions.graph @> jsonb_build_object(
            'steps', jsonb_build_array(jsonb_build_object('bot_id', $1::uuid))
        )",
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn create_definition(
    db: &Db,
    subscription_id: Uuid,
    bot_id: Uuid,
    layout: &WorkflowMetadata,
    draft: Option<&SubscriptionDraft>,
) -> Result {
    let query = query!(
        "INSERT INTO workflow_definitions (subscription_id, bot_id, title, positions, destination, graph, draft)
        VALUES ($1, $2, $3, $4, $5, $6, $7)",
        subscription_id,
        bot_id,
        &*layout.title,
        layout.positions.as_slice(),
        layout.destination.as_deref(),
        layout.graph.as_ref().map(Json) as _,
        draft.map(Json) as _
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn find_definition(db: &Db, subscription_id: Uuid) -> Result<Option<WorkflowDefinition>> {
    let query = query_as!(
        WorkflowDefinition,
        r#"SELECT subscription_id, bot_id, title, positions AS "positions: _", destination,
                NULLIF(graph, 'null'::jsonb) AS "graph: _", draft AS "draft: _"
        FROM workflow_definitions WHERE subscription_id = $1"#,
        subscription_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_locked_definition(db: &Db, subscription_id: Uuid) -> Result<Option<WorkflowDefinition>> {
    let lock = query_scalar!(
        "SELECT subscription_id FROM workflow_definitions WHERE subscription_id = $1 FOR UPDATE",
        subscription_id
    );

    match lock.fetch_optional(db).await? {
        Some(id) => find_definition(db, id).await,
        None => Ok(None),
    }
}

pub async fn list_definitions(db: &Db, subscription_ids: &[Uuid]) -> Result<Vec<WorkflowDefinition>> {
    let query = query_as!(
        WorkflowDefinition,
        r#"SELECT subscription_id, bot_id, title, positions AS "positions: _", destination,
                NULLIF(graph, 'null'::jsonb) AS "graph: _", draft AS "draft: _"
        FROM workflow_definitions WHERE subscription_id = ANY($1)"#,
        subscription_ids
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_drafts(db: &Db, bot_ids: &[Uuid]) -> Result<Vec<WorkflowDefinition>> {
    let query = query_as!(
        WorkflowDefinition,
        r#"SELECT subscription_id, bot_id, title, positions AS "positions: _", destination,
                NULLIF(graph, 'null'::jsonb) AS "graph: _", draft AS "draft: _"
        FROM workflow_definitions
        WHERE bot_id = ANY($1) AND draft IS NOT NULL
        ORDER BY subscription_id DESC"#,
        bot_ids
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_definition_ids(db: &Db, bot_id: Uuid) -> Result<Vec<Uuid>> {
    let query = query_scalar!("SELECT subscription_id FROM workflow_definitions WHERE bot_id = $1", bot_id);
    Ok(query.fetch_all(db).await?)
}

pub async fn delete_definition(db: &Db, subscription_id: Uuid) -> Result {
    let query = query!("DELETE FROM workflow_definitions WHERE subscription_id = $1", subscription_id);
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_bot_definitions(db: &Db, bot_id: Uuid) -> Result {
    let query = query!(
        "DELETE FROM workflow_definitions
        WHERE bot_id = $1 OR (draft IS NOT NULL AND graph @> jsonb_build_object(
            'steps', jsonb_build_array(jsonb_build_object('bot_id', $1::uuid))
        ))",
        bot_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn list_workflow_bots(db: &Db, bot_ids: &[Uuid]) -> Result<Vec<Bot>> {
    let query = query_as!(
        Bot,
        r#"SELECT id, name, display_name, description, soul, model_id,
                tools AS "tools: _", config AS "config: _", avatar AS "avatar: _",
                open_to_everyone, can_join_teams, created_at, updated_at
        FROM bots WHERE id = ANY($1)"#,
        bot_ids
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_notifications(
    db: &Db,
    bot_ids: &[String],
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<Notification>> {
    let query = query_as!(
        Notification,
        r#"WITH answered AS (
            SELECT answers.id, definitions.bot_id, answers.occurred_at, definitions.destination AS title,
                answers.payload ->> 'text' AS text
            FROM events AS requests
            JOIN events AS answers ON answers.causation_id = requests.id
            JOIN subscriptions ON subscriptions.id::text = requests.payload ->> 'subscription_id'
            JOIN workflow_definitions AS definitions ON definitions.subscription_id = subscriptions.id
            WHERE subscriptions.created_by_user_id = $2 AND definitions.destination IS NOT NULL
                AND requests.type = $4 AND answers.type = $5
                AND requests.payload ->> 'bot_id' = ANY($1)
                AND definitions.bot_id::text = requests.payload ->> 'bot_id'
            ORDER BY answers.id DESC LIMIT $3
        ), delivered AS (
            SELECT events.id, (events.payload ->> 'bot_id')::uuid AS bot_id, events.occurred_at,
                events.payload ->> 'title' AS title, events.payload ->> 'text' AS text
            FROM events
            LEFT JOIN subscriptions ON subscriptions.id::text = events.payload ->> 'workflow_id'
            WHERE (subscriptions.id IS NOT NULL OR events.payload ->> 'watchdog' = 'true')
                AND events.type = $6 AND events.payload ->> 'user_id' = $2::uuid::text
                AND events.payload ->> 'bot_id' = ANY($1)
        )
        SELECT id AS "id!", bot_id AS "bot_id!", occurred_at AS "occurred_at!", title, text AS "text!"
        FROM (SELECT * FROM answered UNION ALL SELECT * FROM delivered) AS notifications
        ORDER BY id DESC LIMIT $3"#,
        bot_ids,
        user_id,
        limit,
        BotTurnRequested::NAME,
        BotTurnCompleted::NAME,
        NotificationDelivered::NAME
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_started_workflows(db: &Db, correlation_id: Uuid) -> Result<HashSet<String>> {
    let query = query_scalar!(
        r#"SELECT payload ->> 'workflow_id' AS "workflow_id!" FROM events
        WHERE correlation_id = $1 AND type = $2
        UNION
        SELECT payload -> 'step' ->> 'workflow_id' FROM events
        WHERE correlation_id = $1 AND type = $3 AND payload -> 'step' ->> 'workflow_id' IS NOT NULL"#,
        correlation_id,
        StepReady::NAME,
        StepCompleted::NAME
    );
    Ok(query.fetch_all(db).await?.into_iter().collect())
}

pub async fn list_event_keys(db: &Db, keys: &[String]) -> Result<HashSet<String>> {
    let query = query_scalar!("SELECT key FROM events WHERE key = ANY($1)", keys);
    Ok(query.fetch_all(db).await?.into_iter().collect())
}

pub async fn list_request_events(
    db: &Db,
    request: &On<BotTurnRequested>,
    user_id: Uuid,
) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        "SELECT id FROM events AS requests
        WHERE type = $1 AND payload ->> 'bot_id' = $2::uuid::text
            AND payload ->> 'initiator_user_id' = $3::uuid::text
            AND payload ->> 'conversation_key' = $4 AND payload ->> 'memory_actor_id' = $5
            AND (id <= $6 OR EXISTS (
                SELECT FROM events AS answered
                WHERE answered.type = $7 AND answered.causation_id = requests.id
                    AND answered.payload ->> 'answered_by' = $8::uuid::text
            ))
        ORDER BY id DESC LIMIT 20",
        BotTurnRequested::NAME,
        request.turn.bot_id,
        user_id,
        request.turn.conversation_key,
        request.memory_actor_id,
        request.id(),
        BotTurnSkipped::NAME,
        request.turn.origin_event_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_state(
    db: &Db,
    workflow_id: Uuid,
    bot_id: Uuid,
    name: &str,
) -> Result<Option<WorkflowState>> {
    let query = query_as!(
        WorkflowState,
        "SELECT value, revision FROM workflow_state WHERE workflow_id = $1 AND bot_id = $2 AND name = $3",
        workflow_id,
        bot_id,
        name
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn create_state(
    db: &Db,
    workflow_id: Uuid,
    bot_id: Uuid,
    change: &StateUpdate,
) -> Result<Option<i32>> {
    let query = query_scalar!(
        "INSERT INTO workflow_state (workflow_id, bot_id, name, value, revision) VALUES ($1, $2, $3, $4, 1)
        ON CONFLICT DO NOTHING RETURNING revision",
        workflow_id,
        bot_id,
        &*change.name,
        &*change.value
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_state(
    db: &Db,
    workflow_id: Uuid,
    bot_id: Uuid,
    change: &StateUpdate,
) -> Result<Option<i32>> {
    let query = query_scalar!(
        "UPDATE workflow_state SET value = $4, revision = revision + 1
        WHERE workflow_id = $1 AND bot_id = $2 AND name = $3 AND revision = $5
        RETURNING revision",
        workflow_id,
        bot_id,
        &*change.name,
        &*change.value,
        change.revision
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_state_owner(db: &Db, previous: Uuid, replacement: Uuid) -> Result {
    let query =
        query!("UPDATE workflow_state SET workflow_id = $2 WHERE workflow_id = $1", previous, replacement);
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_state(db: &Db, workflow_id: Uuid) -> Result {
    query!("DELETE FROM workflow_state WHERE workflow_id = $1", workflow_id).execute(db).await?;
    Ok(())
}

pub async fn delete_bot_state(db: &Db, bot_id: Uuid) -> Result {
    let query = query!(
        "DELETE FROM workflow_state WHERE bot_id = $1 OR workflow_id IN (
            SELECT subscription_id FROM workflow_definitions WHERE bot_id = $1
        )",
        bot_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn create_revision(db: &Db, revision: &WorkflowRevision) -> Result {
    let query = query!(
        "INSERT INTO workflow_revisions
            (id, workflow_id, family_id, bot_id, user_id, visibility, conversation_keys, requests, plan,
            delegated)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        revision.id,
        revision.workflow_id,
        revision.family_id,
        revision.bot_id,
        revision.user_id,
        revision.visibility,
        &revision.conversation_keys,
        &revision.requests,
        revision.plan,
        revision.delegated
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_public_revisions(db: &Db, prefix: &str, memory_actor_id: &str) -> Result {
    let query = query!(
        "UPDATE workflow_revisions SET visibility = $2
        WHERE visibility = 'public'
            AND EXISTS (SELECT FROM unnest(conversation_keys) AS key WHERE starts_with(key, $1))",
        prefix,
        memory_actor_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn find_latest_revision(db: &Db, workflow_id: Uuid) -> Result<Option<WorkflowRevision>> {
    let query = query_as!(
        WorkflowRevision,
        "SELECT id, workflow_id, family_id, bot_id, user_id, visibility, conversation_keys, requests, plan,
            delegated
        FROM workflow_revisions WHERE workflow_id = $1 ORDER BY id DESC LIMIT 1",
        workflow_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_latest_revisions(db: &Db, workflow_ids: &[Uuid]) -> Result<Vec<RevisionSummary>> {
    let query = query_as!(
        RevisionSummary,
        "SELECT DISTINCT ON (workflow_id) id, workflow_id, user_id, requests, delegated
        FROM workflow_revisions WHERE workflow_id = ANY($1) ORDER BY workflow_id, id DESC",
        workflow_ids
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_revisions(
    db: &Db,
    family_id: Uuid,
    bot_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<WorkflowRevision>> {
    let query = query_as!(
        WorkflowRevision,
        "SELECT id, workflow_id, family_id, bot_id, user_id, visibility, conversation_keys, requests, plan,
            delegated
        FROM workflow_revisions WHERE family_id = $1 AND bot_id = $2 AND user_id = $3
        ORDER BY id DESC LIMIT 30",
        family_id,
        bot_id,
        user_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_readable_revisions(
    db: &Db,
    bot_id: Uuid,
    user_id: Uuid,
    visibility: &[String],
    workflow_id: Option<Uuid>,
) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        "SELECT id FROM workflow_revisions
        WHERE bot_id = $1 AND user_id = $2 AND visibility = ANY($3) AND ($4::uuid IS NULL OR family_id IN (
            SELECT family_id FROM workflow_revisions WHERE bot_id = $1 AND user_id = $2 AND workflow_id = $4
        ))",
        bot_id,
        user_id,
        visibility,
        workflow_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_workflow_families(
    db: &Db,
    user_id: Uuid,
    workflow_ids: &[Uuid],
) -> Result<Vec<(Uuid, Uuid)>> {
    let query = query!(
        "SELECT workflow_id, family_id FROM workflow_revisions
        WHERE user_id = $1 AND workflow_id = ANY($2) ORDER BY id",
        user_id,
        workflow_ids
    );
    Ok(query.fetch_all(db).await?.into_iter().map(|row| (row.family_id, row.workflow_id)).collect())
}

pub async fn delete_bot_revisions(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM workflow_revisions WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}
