use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use sqlx::types::Json;
use sqlx::{Error, query, query_as, query_scalar};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::event::Event;
use tanuki::events::BotTurnRequested;
use tanuki::models::BotControl;
use tanuki::schema::control::{ControlUpdate, TaskLimits};
use tanuki::schema::permission::{Decision, ToolName};
use uuid::Uuid;

use crate::models::Approval;

pub use tanuki::queries::control::*;

pub struct BotUsage {
    pub requests: i64,
    pub cost: Decimal,
}

pub struct ApprovalCreate<'a> {
    pub bot_id: Uuid,
    pub request_id: Uuid,
    pub workflow_id: &'a str,
    pub step: &'a str,
    pub tool: &'a str,
    pub arguments: &'a str,
    pub confirmers: &'a [Uuid],
    pub expires_at: DateTime<Utc>,
}

pub async fn create_control(db: &Db, bot_id: Uuid) -> Result {
    let query = query!(
        "INSERT INTO bot_controls (bot_id, paused, approval_tools, denied_tools)
        SELECT id, false, '{}', '{}' FROM bots WHERE id = $1 ON CONFLICT (bot_id) DO NOTHING",
        bot_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn get_control_for_update(db: &Db, bot_id: Uuid) -> Result<BotControl> {
    create_control(db, bot_id).await?;
    Ok(find_control_for_update(db, bot_id).await?.ok_or(Error::RowNotFound)?)
}

pub async fn find_control_for_update(db: &Db, bot_id: Uuid) -> Result<Option<BotControl>> {
    let query = query_as!(
        BotControl,
        r#"SELECT bot_id, paused, hourly_usd, daily_usd, hourly_requests, daily_requests,
            approval_tools, tool_grants AS "tool_grants: _", denied_tools,
            task_limits AS "task_limits: _"
        FROM bot_controls WHERE bot_id = $1 FOR UPDATE"#,
        bot_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_control(db: &Db, bot_id: Uuid, policy: &ControlUpdate) -> Result {
    let query = query!(
        "UPDATE bot_controls
        SET paused = $2, hourly_usd = $3, daily_usd = $4, hourly_requests = $5, daily_requests = $6,
            approval_tools = $7, denied_tools = $8, tool_grants = $9
        WHERE bot_id = $1",
        bot_id,
        policy.paused,
        policy.hourly_usd,
        policy.daily_usd,
        policy.hourly_requests,
        policy.daily_requests,
        &names(&policy.approval_tools),
        &names(&policy.denied_tools),
        Json(&policy.tool_grants) as _
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_task_limits(db: &Db, bot_id: Uuid, limits: &TaskLimits) -> Result {
    let query =
        query!("UPDATE bot_controls SET task_limits = $2 WHERE bot_id = $1", bot_id, Json(limits) as _);
    query.execute(db).await?;
    Ok(())
}

pub async fn find_suggested_tools(db: &Db, bot_id: Uuid) -> Result<BTreeMap<ToolName, Decision>> {
    let query = query_scalar!(
        r#"SELECT suggested_tools AS "suggested_tools: Json<BTreeMap<ToolName, Decision>>"
        FROM bot_controls WHERE bot_id = $1"#,
        bot_id
    );
    Ok(query.fetch_optional(db).await?.map(|found| found.0).unwrap_or_default())
}

pub async fn update_suggested_tools(
    db: &Db,
    bot_id: Uuid,
    suggested: &BTreeMap<ToolName, Decision>,
) -> Result {
    let query = query!(
        "UPDATE bot_controls SET suggested_tools = $2 WHERE bot_id = $1",
        bot_id,
        Json(suggested) as _
    );
    query.execute(db).await?;
    Ok(())
}

fn names(tools: &[ToolName]) -> Vec<String> {
    tools.iter().map(ToString::to_string).collect()
}

pub async fn get_usage(db: &Db, bot_id: Uuid, since: DateTime<Utc>) -> Result<BotUsage> {
    let query = query_as!(
        BotUsage,
        r#"SELECT count(*) AS "requests!", COALESCE(sum(cost_usd), 0) AS "cost!"
        FROM bot_request_charges WHERE bot_id = $1 AND created_at >= $2"#,
        bot_id,
        since
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn get_total_cost(db: &Db, since: DateTime<Utc>) -> Result<Decimal> {
    let query = query_scalar!(
        r#"SELECT COALESCE(sum(cost_usd), 0) AS "cost!" FROM bot_request_charges WHERE created_at >= $1"#,
        since
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn create_charge(db: &Db, bot_id: Uuid, now: DateTime<Utc>) -> Result<Uuid> {
    let query = query_scalar!(
        "INSERT INTO bot_request_charges (id, bot_id, created_at) VALUES ($1, $2, $3) RETURNING id",
        Uuid::now_v7(),
        bot_id,
        now
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_charge_cost(db: &Db, charge_id: Uuid, cost: Option<Decimal>) -> Result {
    query!("UPDATE bot_request_charges SET cost_usd = $2 WHERE id = $1", charge_id, cost).execute(db).await?;
    Ok(())
}

pub async fn delete_charges(db: &Db, before: DateTime<Utc>) -> Result {
    query!("DELETE FROM bot_request_charges WHERE created_at < $1", before).execute(db).await?;
    Ok(())
}

pub async fn find_step_approval(db: &Db, request_id: Uuid, step: &str) -> Result<Option<Approval>> {
    let query = query_as!(
        Approval,
        "SELECT * FROM tool_approvals WHERE request_id = $1 AND step = $2",
        request_id,
        step
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_pending_approvals(db: &Db, bot_id: Uuid, now: DateTime<Utc>) -> Result<Vec<Approval>> {
    let query = query_as!(
        Approval,
        "SELECT * FROM tool_approvals WHERE bot_id = $1 AND approved IS NULL AND expires_at > $2
        ORDER BY expires_at",
        bot_id,
        now
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_decidable_approvals(
    db: &Db,
    user_id: Uuid,
    owned_bot_ids: &[Uuid],
    usable_bot_ids: &[Uuid],
    now: DateTime<Utc>,
    limit: i64,
) -> Result<Vec<Approval>> {
    let query = query_as!(
        Approval,
        "SELECT * FROM tool_approvals
        WHERE approved IS NULL AND expires_at > $4
            AND (bot_id = ANY($2) OR bot_id = ANY($3) AND $1 = ANY(confirmers))
        ORDER BY expires_at, id LIMIT $5",
        user_id,
        owned_bot_ids,
        usable_bot_ids,
        now,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_waiting_approvals(
    db: &Db,
    origin_event_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<Approval>> {
    let query = query_as!(
        Approval,
        "SELECT tool_approvals.* FROM tool_approvals JOIN events ON events.id = tool_approvals.request_id
        WHERE events.type = $2 AND events.correlation_id = $1
            AND tool_approvals.approved IS NULL AND tool_approvals.expires_at > $3
            AND (events.payload ->> 'origin_event_id' = $1::uuid::text OR EXISTS (
                SELECT 1 FROM bot_tasks JOIN bot_task_batches AS batch ON batch.id = bot_tasks.batch_id
                WHERE bot_tasks.request_id = events.id AND batch.origin_event_id = $1
            ))
        ORDER BY tool_approvals.expires_at, tool_approvals.id",
        origin_event_id,
        BotTurnRequested::NAME,
        now
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn create_approval(db: &Db, approval: ApprovalCreate<'_>) -> Result<Approval> {
    let query = query_as!(
        Approval,
        "INSERT INTO tool_approvals
            (id, bot_id, request_id, workflow_id, step, tool, arguments, expires_at, confirmers)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING *",
        Uuid::now_v7(),
        approval.bot_id,
        approval.request_id,
        approval.workflow_id,
        approval.step,
        approval.tool,
        approval.arguments,
        approval.expires_at,
        approval.confirmers
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_pending_approval(
    db: &Db,
    bot_id: Uuid,
    approval_id: Uuid,
    reviewer_id: Uuid,
    approved: bool,
    now: DateTime<Utc>,
) -> Result<Option<Approval>> {
    let query = query_as!(
        Approval,
        "UPDATE tool_approvals SET approved = $4, reviewer_id = $3
        WHERE id = $2 AND bot_id = $1 AND approved IS NULL AND expires_at > $5
        RETURNING *",
        bot_id,
        approval_id,
        reviewer_id,
        approved,
        now
    );
    Ok(query.fetch_optional(db).await?)
}
