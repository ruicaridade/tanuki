use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use sqlx::{query, query_as, query_scalar};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::models::BotControl;
use uuid::Uuid;

pub struct Usage {
    pub requests: i64,
    pub cost: Decimal,
}

pub struct ToolApproval {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub request_id: Uuid,
    pub workflow_id: String,
    pub step: String,
    pub tool: String,
    pub arguments: String,
    pub expires_at: DateTime<Utc>,
    pub approved: Option<bool>,
}

pub async fn find_control_for_update(db: &Db, bot_id: Uuid) -> Result<Option<BotControl>> {
    let query = query_as!(
        BotControl,
        r#"SELECT bot_id, paused, hourly_usd, daily_usd, hourly_requests, daily_requests,
                approval_tools, tool_grants AS "tool_grants: _", denied_tools
        FROM bot_controls WHERE bot_id = $1 FOR UPDATE"#,
        bot_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn get_usage(db: &Db, bot_id: Uuid, since: DateTime<Utc>) -> Result<Usage> {
    let query = query_as!(
        Usage,
        r#"SELECT count(*) AS "requests!", coalesce(sum(cost_usd), 0) AS "cost!"
        FROM bot_request_charges WHERE bot_id = $1 AND created_at >= $2"#,
        bot_id,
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

pub async fn delete_charges(db: &Db, bot_id: Uuid, before: DateTime<Utc>) -> Result {
    query!("DELETE FROM bot_request_charges WHERE bot_id = $1 AND created_at < $2", bot_id, before)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn find_step_approval(db: &Db, request_id: Uuid, step: &str) -> Result<Option<ToolApproval>> {
    let query = query_as!(
        ToolApproval,
        "SELECT id, bot_id, request_id, workflow_id, step, tool, arguments, expires_at, approved
        FROM tool_approvals WHERE request_id = $1 AND step = $2",
        request_id,
        step
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn create_approval(db: &Db, approval: &ToolApproval) -> Result {
    let query = query!(
        "INSERT INTO tool_approvals
            (id, bot_id, request_id, workflow_id, step, tool, arguments, expires_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        approval.id,
        approval.bot_id,
        approval.request_id,
        approval.workflow_id,
        approval.step,
        approval.tool,
        approval.arguments,
        approval.expires_at
    );
    query.execute(db).await?;
    Ok(())
}
