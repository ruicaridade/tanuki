use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{query, query_as};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::models::TeamTask;
use tanuki::protocol::TurnActivity;
use uuid::Uuid;

pub struct TurnProgress {
    pub request_id: Uuid,
    pub activity: Option<Json<TurnActivity>>,
    pub tasks: i64,
    pub finished_tasks: i64,
    pub waiting: bool,
}

pub async fn list_turn_progress(
    db: &Db,
    origin_event_id: Uuid,
    event_type: &str,
) -> Result<Vec<TurnProgress>> {
    let query = query_as!(
        TurnProgress,
        r#"SELECT request.id AS request_id, progress.activity AS "activity: _", handed_out.tasks AS "tasks!",
            handed_out.finished_tasks AS "finished_tasks!", handed_out.waiting AS "waiting!"
        FROM events AS request
        LEFT JOIN turn_activities AS progress ON progress.request_id = request.id
        CROSS JOIN LATERAL (
            SELECT count(*) AS tasks,
                count(*) FILTER (WHERE status IN ('COMPLETED', 'FAILED')) AS finished_tasks,
                coalesce(bool_or(batch.finished_at IS NULL), false) AS waiting
            FROM bot_task_batches AS batch JOIN bot_tasks ON bot_tasks.batch_id = batch.id
            WHERE batch.request_id = request.id AND assignee_id IS NULL
        ) AS handed_out
        WHERE request.correlation_id = $1 AND request.type = $2
            AND request.payload ->> 'origin_event_id' = $1::uuid::text
        ORDER BY request.occurred_at, request.id"#,
        origin_event_id,
        event_type
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_team_tasks(db: &Db, origin_event_id: Uuid) -> Result<Vec<TeamTask>> {
    let query = query_as!(
        TeamTask,
        r#"SELECT bot_tasks.id, batch.request_id, bots.name AS bot, bots.display_name AS bot_display_name,
            bots.description AS bot_description, bot_tasks.text, bot_tasks.status AS "status: _",
            bot_tasks.result, ARRAY(
                SELECT progress.activity FROM turn_activities AS progress
                WHERE progress.request_id = bot_tasks.request_id OR progress.request_id IN (
                    SELECT question.request_id FROM bot_task_batches AS question
                    WHERE question.parent_task_id = bot_tasks.id
                )
                ORDER BY progress.request_id
            ) AS "activities!: Vec<Json<TurnActivity>>", EXISTS (
                SELECT 1 FROM tool_approvals AS approval
                WHERE approval.request_id = bot_tasks.request_id
                    AND approval.approved IS NULL AND approval.expires_at > now()
            ) AS "awaiting_approval!"
        FROM bot_tasks JOIN bot_task_batches AS batch ON batch.id = bot_tasks.batch_id
        JOIN bots ON bots.id = bot_tasks.assignee_id
        WHERE batch.origin_event_id = $1
        ORDER BY batch.id, bot_tasks.position"#,
        origin_event_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn delete_turn_activities(db: &Db, before: DateTime<Utc>) -> Result {
    query!("DELETE FROM turn_activities WHERE updated_at < $1", before).execute(db).await?;
    Ok(())
}
