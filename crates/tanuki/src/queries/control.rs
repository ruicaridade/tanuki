use sqlx::query_as;
use uuid::Uuid;

use crate::db::Db;
use crate::error::Result;
use crate::models::BotControl;

pub async fn find_control(db: &Db, bot_id: Uuid) -> Result<Option<BotControl>> {
    let query = query_as!(
        BotControl,
        r#"SELECT bot_id, paused, hourly_usd, daily_usd, hourly_requests, daily_requests,
                approval_tools, tool_grants AS "tool_grants: _", denied_tools,
                task_limits AS "task_limits: _"
        FROM bot_controls WHERE bot_id = $1"#,
        bot_id
    );
    Ok(query.fetch_optional(db).await?)
}
