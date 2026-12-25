use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use sqlx::types::Json;
use sqlx::{query, query_as, query_scalar};
use tanuki::Result;
use tanuki::clock::utc_now;
use tanuki::db::Db;
use tanuki::schema::control::TaskStatus;
use uuid::Uuid;

pub struct TaskBatch {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub request_id: Uuid,
    pub origin_event_id: Uuid,
    pub conversation_key: String,
    pub participants: Json<Vec<Option<Uuid>>>,
    pub round: i32,
    pub team_id: Option<Uuid>,
    pub parent_task_id: Option<Uuid>,
}

pub struct BotTask {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub position: i32,
    pub assignee_id: Option<Uuid>,
    pub text: String,
    pub status: TaskStatus,
    pub result: Option<String>,
    pub checks: Option<Uuid>,
    pub unchecked_reason: Option<String>,
}

pub struct TaskCreate {
    pub id: Uuid,
    pub assignee_id: Option<Uuid>,
    pub text: String,
    pub checks: Option<Uuid>,
    pub unchecked_reason: Option<String>,
}

pub struct TaskOutcome<'a> {
    pub status: TaskStatus,
    pub result: Option<&'a str>,
    pub cost_usd: Option<Decimal>,
}

pub async fn create_batch(db: &Db, batch: &TaskBatch) -> Result {
    let query = query!(
        "INSERT INTO bot_task_batches
            (id, bot_id, request_id, origin_event_id, conversation_key, participants, round, team_id,
            parent_task_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        batch.id,
        batch.bot_id,
        batch.request_id,
        batch.origin_event_id,
        batch.conversation_key,
        &batch.participants as _,
        batch.round,
        batch.team_id,
        batch.parent_task_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn create_tasks(db: &Db, batch_id: Uuid, tasks: &[TaskCreate]) -> Result {
    let ids: Vec<_> = tasks.iter().map(|task| task.id).collect();
    let assignee_ids: Vec<_> = tasks.iter().map(|task| task.assignee_id).collect();
    let texts: Vec<_> = tasks.iter().map(|task| task.text.clone()).collect();
    let checks: Vec<_> = tasks.iter().map(|task| task.checks).collect();
    let reasons: Vec<_> = tasks.iter().map(|task| task.unchecked_reason.clone()).collect();
    let query = query!(
        "INSERT INTO bot_tasks (id, batch_id, position, assignee_id, text, checks, unchecked_reason, status)
        SELECT task.id, $1, task.position, task.assignee_id, task.text, task.checks, task.unchecked_reason, $7
        FROM unnest($2::uuid[], $3::uuid[], $4::text[], $5::uuid[], $6::text[]) WITH ORDINALITY
            AS task (id, assignee_id, text, checks, unchecked_reason, position)",
        batch_id,
        &ids,
        &assignee_ids as &[Option<Uuid>],
        &texts,
        &checks as &[Option<Uuid>],
        &reasons as &[Option<String>],
        TaskStatus::Queued as _
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn find_task(db: &Db, task_id: Uuid) -> Result<Option<BotTask>> {
    let query = query_as!(
        BotTask,
        r#"SELECT id, batch_id, position, assignee_id, text, status AS "status: _", result, checks,
            unchecked_reason
        FROM bot_tasks WHERE id = $1"#,
        task_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_batch(db: &Db, batch_id: Uuid) -> Result<Option<TaskBatch>> {
    let query = query_as!(
        TaskBatch,
        r#"SELECT id, bot_id, request_id, origin_event_id, conversation_key,
            participants AS "participants: _", round, team_id, parent_task_id
        FROM bot_task_batches WHERE id = $1"#,
        batch_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_task_batch(db: &Db, task_id: Uuid) -> Result<Option<TaskBatch>> {
    let query = query_as!(
        TaskBatch,
        r#"SELECT batch.id, batch.bot_id, batch.request_id, batch.origin_event_id, batch.conversation_key,
            batch.participants AS "participants: _", batch.round, batch.team_id,
            batch.parent_task_id
        FROM bot_task_batches AS batch JOIN bot_tasks ON bot_tasks.batch_id = batch.id
        WHERE bot_tasks.id = $1"#,
        task_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_open_batches(db: &Db, bot_id: Uuid, conversation_key: &str) -> Result<Vec<TaskBatch>> {
    let query = query_as!(
        TaskBatch,
        r#"SELECT id, bot_id, request_id, origin_event_id, conversation_key,
            participants AS "participants: _", round, team_id, parent_task_id
        FROM bot_task_batches
        WHERE bot_id = $1 AND conversation_key = $2 AND finished_at IS NULL ORDER BY id"#,
        bot_id,
        conversation_key
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_settled_batches(db: &Db, bot_id: Uuid) -> Result<Vec<TaskBatch>> {
    let query = query_as!(
        TaskBatch,
        r#"SELECT id, bot_id, request_id, origin_event_id, conversation_key,
            participants AS "participants: _", round, team_id, parent_task_id
        FROM bot_task_batches AS batch
        WHERE bot_id = $1 AND finished_at IS NULL AND NOT EXISTS (
            SELECT 1 FROM bot_tasks WHERE batch_id = batch.id AND status IN ('QUEUED', 'RUNNING', 'WAITING')
        ) AND (
            parent_task_id IS NULL
            OR EXISTS (SELECT 1 FROM bot_tasks AS parent WHERE parent.id = parent_task_id AND parent.status = 'WAITING')
        )
        ORDER BY id"#,
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_open_questions(db: &Db, task_id: Uuid) -> Result<Vec<TaskBatch>> {
    let query = query_as!(
        TaskBatch,
        r#"WITH RECURSIVE questions AS (
            SELECT batch.* FROM bot_task_batches AS batch
            WHERE batch.parent_task_id = $1 AND batch.finished_at IS NULL
            UNION
            SELECT batch.* FROM questions
            JOIN bot_tasks ON bot_tasks.batch_id = questions.id
            JOIN bot_task_batches AS batch ON batch.parent_task_id = bot_tasks.id AND batch.finished_at IS NULL
        )
        SELECT id AS "id!", bot_id AS "bot_id!", request_id AS "request_id!",
            origin_event_id AS "origin_event_id!", conversation_key AS "conversation_key!",
            participants AS "participants!: _", round AS "round!", team_id, parent_task_id
        FROM questions ORDER BY id"#,
        task_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn exists_open_question(db: &Db, task_id: Uuid) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM bot_task_batches WHERE parent_task_id = $1 AND finished_at IS NULL
        ) AS "exists!""#,
        task_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_waiting_bots(
    db: &Db,
    leader_id: Uuid,
    conversation_key: &str,
    bot_id: Uuid,
) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        r#"WITH RECURSIVE handed AS (
            SELECT coalesce(parent.assignee_id, batch.bot_id) AS asker_id, task.assignee_id
            FROM bot_task_batches AS batch
            JOIN bot_tasks AS task ON task.batch_id = batch.id
            LEFT JOIN bot_tasks AS parent ON parent.id = batch.parent_task_id
            WHERE batch.bot_id = $1 AND batch.conversation_key = $2 AND batch.finished_at IS NULL
                AND task.status IN ('QUEUED', 'RUNNING', 'WAITING')
        ), waiting AS (
            SELECT asker_id FROM handed WHERE assignee_id = $3
            UNION
            SELECT handed.asker_id FROM handed JOIN waiting ON handed.assignee_id = waiting.asker_id
        )
        SELECT asker_id AS "asker_id!" FROM waiting"#,
        leader_id,
        conversation_key,
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn count_origin_tasks(db: &Db, bot_id: Uuid, origin_event_id: Uuid) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT count(*) AS "count!"
        FROM bot_tasks JOIN bot_task_batches AS batch ON batch.id = bot_tasks.batch_id
        WHERE batch.bot_id = $1 AND batch.origin_event_id = $2"#,
        bot_id,
        origin_event_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn exists_request_batch(db: &Db, request_id: Uuid) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM bot_task_batches WHERE request_id = $1) AS "exists!""#,
        request_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn exists_unanswered_batch(db: &Db, origin_event_id: Uuid, outcome_types: &[&str]) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM bot_task_batches AS batch
            WHERE origin_event_id = $1 AND (
                finished_at IS NULL
                OR follow_up_id IS NOT NULL AND NOT EXISTS (
                    SELECT 1 FROM events
                    WHERE events.causation_id = batch.follow_up_id AND events.type = ANY($2)
                )
            )
        ) AS "exists!""#,
        origin_event_id,
        outcome_types as &[&str]
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_finished_batch(db: &Db, batch_id: Uuid, follow_up_id: Option<Uuid>) -> Result {
    query!(
        "UPDATE bot_task_batches SET finished_at = $2, follow_up_id = $3 WHERE id = $1",
        batch_id,
        utc_now(),
        follow_up_id
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn list_tasks(db: &Db, batch_id: Uuid) -> Result<Vec<BotTask>> {
    let query = query_as!(
        BotTask,
        r#"SELECT id, batch_id, position, assignee_id, text, status AS "status: _", result, checks,
            unchecked_reason
        FROM bot_tasks WHERE batch_id = $1 ORDER BY position"#,
        batch_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_queued_tasks(db: &Db, bot_id: Uuid, limit: i64) -> Result<Vec<BotTask>> {
    let query = query_as!(
        BotTask,
        r#"SELECT bot_tasks.id, batch_id, position, assignee_id, text, status AS "status: _", result, checks,
            unchecked_reason
        FROM bot_tasks JOIN bot_task_batches AS batch ON batch.id = bot_tasks.batch_id
        WHERE batch.bot_id = $1 AND batch.finished_at IS NULL AND status = 'QUEUED' AND (
            checks IS NULL
            OR EXISTS (SELECT 1 FROM bot_tasks AS done WHERE done.id = bot_tasks.checks AND done.status = 'COMPLETED')
        )
        ORDER BY position, batch_id LIMIT $2"#,
        bot_id,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn count_running_tasks(db: &Db, bot_id: Uuid) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT count(*) AS "count!"
        FROM bot_tasks JOIN bot_task_batches AS batch ON batch.id = bot_tasks.batch_id
        WHERE batch.bot_id = $1 AND batch.finished_at IS NULL AND status = 'RUNNING'"#,
        bot_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_running_requests(db: &Db, batch_id: Uuid) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        r#"SELECT request_id AS "request_id!" FROM bot_tasks
        WHERE batch_id = $1 AND status = 'RUNNING' AND request_id IS NOT NULL ORDER BY position"#,
        batch_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn update_started_task(db: &Db, task_id: Uuid, request_id: Uuid) -> Result {
    query!("UPDATE bot_tasks SET status = 'RUNNING', request_id = $2 WHERE id = $1", task_id, request_id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn update_running_task(db: &Db, task_id: Uuid, outcome: TaskOutcome<'_>) -> Result<bool> {
    let updated = query!(
        "UPDATE bot_tasks SET status = $2, result = $3,
            cost_usd = CASE WHEN $4::numeric IS NULL THEN cost_usd ELSE coalesce(cost_usd, 0) + $4 END
        WHERE id = $1 AND status = 'RUNNING'",
        task_id,
        outcome.status as _,
        outcome.result,
        outcome.cost_usd
    )
    .execute(db)
    .await?;
    Ok(updated.rows_affected() > 0)
}

pub async fn update_unneeded_check(db: &Db, task_id: Uuid) -> Result {
    query!("UPDATE bot_tasks SET status = 'STOPPED' WHERE checks = $1 AND status = 'QUEUED'", task_id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn update_unaffordable_tasks(db: &Db, bot_id: Uuid, budget: Decimal) -> Result {
    query!(
        "UPDATE bot_tasks SET status = 'SKIPPED'
        WHERE status = 'QUEUED' AND batch_id IN (
            SELECT open.id FROM bot_task_batches AS open
            WHERE open.bot_id = $1 AND open.finished_at IS NULL AND $2 <= (
                SELECT sum(cost_usd) FROM bot_tasks AS spent
                JOIN bot_task_batches AS batch ON batch.id = spent.batch_id
                WHERE batch.bot_id = $1 AND batch.origin_event_id = open.origin_event_id
            )
        )",
        bot_id,
        budget
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn update_stopped_tasks(db: &Db, batch_id: Uuid) -> Result {
    query!(
        "UPDATE bot_tasks SET status = 'STOPPED' WHERE batch_id = $1 AND status IN ('QUEUED', 'RUNNING', 'WAITING')",
        batch_id
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn delete_finished_batches(db: &Db, before: DateTime<Utc>) -> Result {
    query!("DELETE FROM bot_task_batches WHERE finished_at < $1", before).execute(db).await?;
    Ok(())
}
