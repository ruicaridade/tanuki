use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use sqlx::{query, query_as, query_scalar};
use tanuki::prelude::*;
use tanuki_workflows::events::NotificationDelivered;

use crate::events::{
    ApprovalRequired, AuditCompleted, AuditRequested, ExpectationsRequested, FailureDetected,
    MaintenanceChecked, OutageUpdated, ProbeRequested, RepairApplied, RepairApproved, RepairDeferred,
    RepairExhausted, RepairProposed, RepairRequested, RepairVerified, RunHealthy, RunInspected,
    ScenarioRequested, SimulationCompleted, VerificationInconclusive, VerificationRequested,
    WorkflowActivated,
};
use crate::models::{HealthCosts, HealthCounts};
use crate::schema::RecoveryEntry;

const VERIFIED: [&str; 3] = [WorkflowActivated::NAME, MaintenanceChecked::NAME, RepairApplied::NAME];
const FINISHED: [&str; 2] = [BotTurnCompleted::NAME, BotTurnFailed::NAME];
const RECOVERY: [&str; 24] = [
    FailureDetected::NAME,
    VerificationRequested::NAME,
    ExpectationsRequested::NAME,
    ScenarioRequested::NAME,
    ProbeRequested::NAME,
    RepairRequested::NAME,
    RepairProposed::NAME,
    SimulationCompleted::NAME,
    VerificationInconclusive::NAME,
    MaintenanceChecked::NAME,
    WorkflowActivated::NAME,
    RunHealthy::NAME,
    ApprovalRequired::NAME,
    RepairApproved::NAME,
    RepairApplied::NAME,
    RepairDeferred::NAME,
    RepairVerified::NAME,
    RepairExhausted::NAME,
    AuditRequested::NAME,
    AuditCompleted::NAME,
    BotTurnRequested::NAME,
    BotTurnCompleted::NAME,
    BotTurnFailed::NAME,
    BotTurnSkipped::NAME,
];
const HEALTH: [&str; 12] = [
    RunInspected::NAME,
    FailureDetected::NAME,
    RepairRequested::NAME,
    RepairApplied::NAME,
    AuditRequested::NAME,
    ApprovalRequired::NAME,
    RepairExhausted::NAME,
    VerificationInconclusive::NAME,
    VerificationRequested::NAME,
    WorkflowActivated::NAME,
    MaintenanceChecked::NAME,
    RepairVerified::NAME,
];
const PRICED: [&str; 5] = [
    AuditRequested::NAME,
    ExpectationsRequested::NAME,
    ProbeRequested::NAME,
    ScenarioRequested::NAME,
    RepairRequested::NAME,
];

pub async fn exists_completed_turn(db: &Db, run_id: Uuid, subscription_id: Uuid) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT FROM events AS request
            JOIN events AS completed ON completed.causation_id = request.id AND completed.type = $4
            WHERE request.causation_id = $1 AND request.type = $3
                AND request.payload ->> 'subscription_id' = $2::uuid::text
        ) AS "exists!""#,
        run_id,
        subscription_id,
        BotTurnRequested::NAME,
        BotTurnCompleted::NAME
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn exists_answered_turn(db: &Db, request_id: Uuid) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT FROM events WHERE causation_id = $1 AND type = $2 AND payload ->> 'reason' = 'answered'
        ) AS "exists!""#,
        request_id,
        BotTurnSkipped::NAME
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn exists_verified_revision(db: &Db, revision_id: Uuid) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT FROM events
            WHERE type = ANY($2) AND payload -> 'incident' ->> 'revision_id' = $1::uuid::text
        ) AS "exists!""#,
        revision_id,
        &VERIFIED as &[&str]
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn find_outage(db: &Db, correlation_id: Uuid) -> Result<Option<Uuid>> {
    let query = query_scalar!(
        "SELECT id FROM events WHERE type = $1 AND correlation_id = $2 ORDER BY id DESC LIMIT 1",
        OutageUpdated::NAME,
        correlation_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_recovery(db: &Db, workflow_id: Uuid) -> Result<Option<Uuid>> {
    let query = query_scalar!("SELECT event_id FROM workflow_recovery WHERE workflow_id = $1", workflow_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_recovery(db: &Db, workflow_id: Uuid, event_id: Uuid) -> Result {
    let query = query!(
        "INSERT INTO workflow_recovery (workflow_id, event_id) VALUES ($1, $2)
        ON CONFLICT (workflow_id) DO UPDATE SET event_id = excluded.event_id",
        workflow_id,
        event_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_recovery(db: &Db, workflow_id: Uuid, event_id: Uuid) -> Result {
    let query = query!(
        "DELETE FROM workflow_recovery WHERE workflow_id = $1 AND event_id = $2",
        workflow_id,
        event_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn list_recovery_events(db: &Db, correlation_id: Uuid) -> Result<Vec<RecoveryEntry>> {
    let query = query_as!(
        RecoveryEntry,
        "SELECT id AS event_id, type AS event_type, occurred_at FROM events
        WHERE correlation_id = $1 AND type = ANY($2)
        ORDER BY id",
        correlation_id,
        &RECOVERY as &[&str]
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_failures(db: &Db, family_id: Uuid) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        "SELECT id FROM events
        WHERE type = $1 AND payload -> 'incident' ->> 'family_id' = $2::uuid::text
        ORDER BY id DESC
        LIMIT 30",
        FailureDetected::NAME,
        family_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_repair_records(db: &Db, revision_ids: &[Uuid], event_types: &[&str]) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        "SELECT id FROM events
        WHERE type = ANY($2) AND payload -> 'incident' ->> 'revision_id' = ANY($1::uuid[]::text[])
        ORDER BY id DESC
        LIMIT 20",
        revision_ids,
        event_types as &[&str]
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_audit_costs(db: &Db, bot_id: Uuid, since: DateTime<Utc>) -> Result<Vec<Option<Decimal>>> {
    let query = query_scalar!(
        "SELECT (finished.payload -> 'usage' ->> 'cost_usd')::numeric FROM events AS audit
        LEFT JOIN events AS finished ON finished.type = ANY($4)
            AND finished.payload ->> 'origin_event_id' = audit.id::text
            AND finished.occurred_at >= $2
        WHERE audit.type = $3 AND audit.occurred_at >= $2
            AND audit.payload -> 'incident' ->> 'bot_id' = $1::uuid::text",
        bot_id,
        since,
        AuditRequested::NAME,
        &FINISHED as &[&str]
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_health_counts(
    db: &Db,
    user_id: Uuid,
    families: &[String],
    since: DateTime<Utc>,
) -> Result<Vec<HealthCounts>> {
    let query = query_as!(
        HealthCounts,
        r#"WITH records AS (
            SELECT id, type, occurred_at, correlation_id, payload -> 'incident' AS incident,
                COALESCE(
                    payload -> 'incident' ->> 'family_id',
                    payload -> 'incident' ->> 'workflow_id',
                    payload ->> 'family_id'
                ) AS family,
                COALESCE(payload -> 'incident' ->> 'user_id', payload ->> 'user_id') AS owner,
                COALESCE(payload -> 'incident' ->> 'workflow_id', payload ->> 'workflow_id') AS workflow,
                COALESCE(payload -> 'incident' ->> 'occurrence', payload ->> 'occurrence') AS occurrence
            FROM events
            WHERE type = ANY($4) AND occurred_at >= $3
        )
        SELECT record.family AS "family!",
            MAX(record.occurred_at) AS "last_activity!",
            COUNT(DISTINCT (record.workflow, record.occurrence)) FILTER (WHERE record.type IN ($5, $6))
                AS "runs!",
            COUNT(*) FILTER (WHERE record.type = $6) AS "failures!",
            COUNT(*) FILTER (WHERE record.type = $7) AS "attempts!",
            COUNT(*) FILTER (WHERE record.type = $8) AS "applied!",
            COUNT(*) FILTER (WHERE record.type = $8 AND record.incident ->> 'approval' IS NOT NULL)
                AS "approved!",
            COUNT(*) FILTER (WHERE record.type = $8 AND confirmed.id IS NOT NULL) AS "verified!",
            COUNT(*) FILTER (WHERE report.type = $10) AS "notices!",
            COUNT(*) FILTER (WHERE report.type = $9) AS "audits!",
            COUNT(*) FILTER (WHERE report.type = $9 AND report.payload ->> 'outcome' = 'matched')
                AS "matches!",
            COUNT(*) FILTER (WHERE report.type = $9 AND report.payload ->> 'outcome' = 'mismatch')
                AS "mismatches!"
        FROM records AS record
        LEFT JOIN events AS report ON report.causation_id = record.id
            AND (report.type = $9 OR (report.type = $10 AND report.payload ->> 'watchdog' = 'true'))
        LEFT JOIN events AS confirmed ON record.type = $8 AND confirmed.type = $11
            AND confirmed.correlation_id = record.correlation_id
            AND confirmed.payload -> 'incident' ->> 'revision_id' = record.incident ->> 'revision_id'
        WHERE record.owner = $1::uuid::text AND record.family = ANY($2)
        GROUP BY record.family
        ORDER BY MAX(record.occurred_at) DESC"#,
        user_id,
        families,
        since,
        &HEALTH as &[&str],
        RunInspected::NAME,
        FailureDetected::NAME,
        RepairRequested::NAME,
        RepairApplied::NAME,
        AuditCompleted::NAME,
        NotificationDelivered::NAME,
        RepairVerified::NAME
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_health_costs(
    db: &Db,
    user_id: Uuid,
    families: &[String],
    since: DateTime<Utc>,
) -> Result<Vec<HealthCosts>> {
    let query = query_as!(
        HealthCosts,
        r#"WITH costs AS (
            SELECT request.type,
                COALESCE(
                    request.payload -> 'incident' ->> 'family_id',
                    request.payload -> 'incident' ->> 'workflow_id'
                ) AS family,
                request.payload -> 'incident' ->> 'initial' = 'true'
                    AND request.payload -> 'incident' ->> 'attempt' = '0' AS verification,
                (finished.payload -> 'usage' ->> 'cost_usd')::numeric AS cost
            FROM events AS request
            JOIN events AS finished ON finished.type = ANY($6)
                AND finished.payload ->> 'origin_event_id' = request.id::text
                AND finished.occurred_at >= $3
            WHERE request.type = ANY($5) AND request.occurred_at >= $3
                AND request.payload -> 'incident' ->> 'user_id' = $1::uuid::text
        )
        SELECT family AS "family!",
            COALESCE(SUM(cost) FILTER (WHERE type = $4), 0) AS "audit!",
            COALESCE(SUM(cost) FILTER (WHERE type <> $4 AND verification), 0) AS "verification!",
            COALESCE(SUM(cost) FILTER (WHERE type <> $4 AND NOT verification), 0) AS "repair!",
            COUNT(*) FILTER (WHERE cost IS NULL) AS "unpriced!"
        FROM costs
        WHERE family = ANY($2)
        GROUP BY family"#,
        user_id,
        families,
        since,
        AuditRequested::NAME,
        &PRICED as &[&str],
        &FINISHED as &[&str]
    );
    Ok(query.fetch_all(db).await?)
}
