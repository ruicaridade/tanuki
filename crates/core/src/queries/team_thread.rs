use chrono::{DateTime, Utc};
use sqlx::{query_as, query_scalar};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::event::Event;
use tanuki::events::{
    ApiMessageReceived, BotTurnCompleted, BotTurnRequested, TURN_OUTCOMES, TeamMessageReceived,
};
use tanuki::memory::PUBLIC_MEMORY_ACTOR;
use tanuki::schema::control::TaskStatus;
use uuid::Uuid;

pub struct Thread {
    pub id: Uuid,
    pub team_id: Uuid,
    pub team: String,
    pub leader_id: Uuid,
    pub conversation_key: String,
    pub title: Option<String>,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub working: bool,
}

#[derive(Default)]
pub struct ThreadFilter<'a> {
    pub team_id: Option<Uuid>,
    pub thread_id: Option<Uuid>,
    pub participant_id: Option<Uuid>,
    pub memory_actor_ids: &'a [String],
    pub bot_ids: &'a [Uuid],
    pub before: Option<Uuid>,
    pub limit: i64,
}

pub struct ThreadPage<'a> {
    pub thread: &'a Thread,
    pub bot_ids: &'a [Uuid],
    pub before: Option<Uuid>,
    pub limit: i64,
}

pub struct ThreadTask {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub asker_id: Uuid,
    pub bot_id: Uuid,
    pub checks: Option<Uuid>,
    pub is_question: bool,
    pub text: String,
    pub status: TaskStatus,
    pub awaiting_approval: bool,
}

pub struct ThreadMessage {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub message_id: Uuid,
    pub email: Option<String>,
    pub bot_id: Uuid,
    pub text: String,
    pub outcome: Option<String>,
    pub reason: Option<String>,
    pub awaiting_approval: bool,
}

pub struct ThreadReply {
    pub id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub bot_id: Uuid,
    pub asker_id: Option<Uuid>,
    pub reply_to: Option<Uuid>,
    pub text: String,
    pub failed: bool,
}

pub async fn list_threads(db: &Db, filter: ThreadFilter<'_>) -> Result<Vec<Thread>> {
    let query = query_as!(
        Thread,
        r#"WITH handed AS (
            SELECT team_id, bot_id, conversation_key, (array_agg(id ORDER BY id))[1] AS id,
                min(created_at) AS started_at, greatest(max(created_at), max(finished_at)) AS worked_at,
                bool_or(finished_at IS NULL) AS working,
                bool_or(participants @> to_jsonb(ARRAY[$8::uuid])) AS joined
            FROM bot_task_batches
            WHERE team_id IS NOT NULL AND ($1::uuid IS NULL OR team_id = $1) AND bot_id = ANY($3)
            GROUP BY team_id, bot_id, conversation_key
        ), threads AS (
            SELECT handed.*, teams.name AS team, greatest(worked_at, written.latest_at) AS updated_at,
                first.request_id, (
                    SELECT left(text, 200) FROM bot_tasks
                    WHERE batch_id = first.id AND (assignee_id IS NULL OR assignee_id = ANY($3))
                    ORDER BY position LIMIT 1
                ) AS title
            FROM handed
            JOIN teams ON teams.id = handed.team_id
            JOIN bot_task_batches AS first ON first.id = handed.id
            CROSS JOIN LATERAL (
                SELECT max(occurred_at) AS latest_at,
                    coalesce(bool_or(payload ->> 'user_id' = $8::uuid::text), false) AS joined
                FROM events
                WHERE type = $9 AND payload ->> 'bot_id' = handed.bot_id::text
                    AND payload ->> 'conversation_key' = handed.conversation_key
                    AND payload ->> 'team_id' = handed.team_id::text
            ) AS written
            WHERE $8::uuid IS NULL OR teams.leader_id = ANY($3) AND (handed.joined OR written.joined)
        )
        SELECT threads.id AS "id!", threads.team_id AS "team_id!", threads.team, threads.bot_id AS leader_id,
            threads.conversation_key, threads.started_at AS "started_at!", threads.updated_at AS "updated_at!",
            threads.working AS "working!", threads.title
        FROM threads JOIN events AS request ON request.id = threads.request_id
        WHERE ($4::uuid IS NULL OR threads.id = $4) AND ($5::uuid IS NULL OR threads.id < $5)
            AND CASE WHEN request.payload ->> 'memory_actor_id' = $7 THEN coalesce((
                SELECT memory_actor_id FROM narrowed_conversations
                WHERE starts_with(threads.conversation_key, prefix) ORDER BY length(prefix) DESC LIMIT 1
            ), $7) ELSE request.payload ->> 'memory_actor_id' END = ANY($2)
        ORDER BY CASE WHEN $8::uuid IS NULL THEN NULL ELSE threads.updated_at END DESC, threads.id DESC
        LIMIT $6"#,
        filter.team_id,
        filter.memory_actor_ids,
        filter.bot_ids,
        filter.thread_id,
        filter.before,
        filter.limit,
        PUBLIC_MEMORY_ACTOR,
        filter.participant_id,
        TeamMessageReceived::NAME
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn get_latest_request(db: &Db, thread: &Thread) -> Result<Uuid> {
    let query = query_scalar!(
        "SELECT request_id FROM bot_task_batches
        WHERE bot_id = $1 AND conversation_key = $2 AND team_id = $3 AND parent_task_id IS NULL
        ORDER BY id DESC LIMIT 1",
        thread.leader_id,
        thread.conversation_key,
        thread.team_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_people(db: &Db, leader_id: Uuid, conversation_key: &str) -> Result<Vec<Option<Uuid>>> {
    let query = query_scalar!(
        "SELECT person::uuid FROM bot_task_batches, jsonb_array_elements_text(participants) AS person
        WHERE bot_id = $1 AND conversation_key = $2
        UNION
        SELECT (payload ->> 'user_id')::uuid FROM events
        WHERE type = $3 AND payload ->> 'bot_id' = $1::uuid::text AND payload ->> 'conversation_key' = $2",
        leader_id,
        conversation_key,
        TeamMessageReceived::NAME
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_writers(db: &Db, leader_id: Uuid, conversation_key: &str) -> Result<Vec<Option<Uuid>>> {
    let query = query_scalar!(
        "SELECT DISTINCT (payload ->> 'user_id')::uuid FROM events
        WHERE type = $3 AND payload ->> 'bot_id' = $1 AND payload ->> 'conversation_key' = $2",
        leader_id.to_string(),
        conversation_key,
        TeamMessageReceived::NAME
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_unanswered_requests(db: &Db, leader_id: Uuid, conversation_key: &str) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        "SELECT request.id FROM events AS message
        JOIN events AS request ON request.causation_id = message.id AND request.type = $4
        WHERE message.type = $3 AND message.payload ->> 'bot_id' = $1
            AND message.payload ->> 'conversation_key' = $2
            AND message.payload ->> 'recipient_id' <> $1
            AND NOT EXISTS (
                SELECT 1 FROM events AS outcome
                WHERE outcome.causation_id = request.id AND outcome.type = ANY($5)
            )
        ORDER BY request.id",
        leader_id.to_string(),
        conversation_key,
        TeamMessageReceived::NAME,
        BotTurnRequested::NAME,
        &TURN_OUTCOMES as &[&str]
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_tasks(db: &Db, page: &ThreadPage<'_>) -> Result<Vec<ThreadTask>> {
    let query = query_as!(
        ThreadTask,
        r#"SELECT task.id, batch.created_at, coalesce(parent.assignee_id, batch.bot_id) AS "asker_id!",
            coalesce(task.assignee_id, batch.bot_id) AS "bot_id!", task.checks,
            batch.parent_task_id IS NOT NULL AS "is_question!", task.text, task.status AS "status: _",
            EXISTS (
                SELECT 1 FROM tool_approvals AS approval
                WHERE approval.request_id = task.request_id
                    AND approval.approved IS NULL AND approval.expires_at > now()
            ) AS "awaiting_approval!"
        FROM bot_task_batches AS batch
        JOIN bot_tasks AS task ON task.batch_id = batch.id
        LEFT JOIN bot_tasks AS parent ON parent.id = batch.parent_task_id
        WHERE batch.bot_id = $1 AND batch.conversation_key = $2 AND batch.team_id = $3
            AND (task.assignee_id IS NULL OR task.assignee_id = ANY($4))
            AND (parent.assignee_id IS NULL OR parent.assignee_id = ANY($4))
            AND ($5::uuid IS NULL OR task.id < $5)
        ORDER BY task.id DESC LIMIT $6"#,
        page.thread.leader_id,
        page.thread.conversation_key,
        page.thread.team_id,
        page.bot_ids,
        page.before,
        page.limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_results(db: &Db, page: &ThreadPage<'_>) -> Result<Vec<ThreadReply>> {
    let query = query_as!(
        ThreadReply,
        r#"SELECT outcome.id, outcome.occurred_at, coalesce(task.assignee_id, batch.bot_id) AS "bot_id!",
            coalesce(parent.assignee_id, batch.bot_id) AS asker_id, task.id AS reply_to,
            coalesce(task.result, '') AS "text!", task.status = 'FAILED' AS "failed!"
        FROM bot_task_batches AS batch
        JOIN bot_tasks AS task ON task.batch_id = batch.id
        LEFT JOIN bot_tasks AS parent ON parent.id = batch.parent_task_id
        JOIN LATERAL (
            SELECT id, occurred_at FROM events
            WHERE causation_id = task.request_id AND type = ANY($5) ORDER BY id DESC LIMIT 1
        ) AS outcome ON true
        WHERE batch.bot_id = $1 AND batch.conversation_key = $2 AND batch.team_id = $3
            AND task.status IN ('COMPLETED', 'FAILED')
            AND (task.assignee_id IS NULL OR task.assignee_id = ANY($4))
            AND (parent.assignee_id IS NULL OR parent.assignee_id = ANY($4))
            AND ($6::uuid IS NULL OR outcome.id < $6)
        ORDER BY outcome.id DESC LIMIT $7"#,
        page.thread.leader_id,
        page.thread.conversation_key,
        page.thread.team_id,
        page.bot_ids,
        &TURN_OUTCOMES as &[&str],
        page.before,
        page.limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_messages(db: &Db, page: &ThreadPage<'_>) -> Result<Vec<ThreadMessage>> {
    let query = query_as!(
        ThreadMessage,
        r#"SELECT message.id, message.occurred_at, (message.payload ->> 'message_id')::uuid AS "message_id!",
            users.email AS "email?", (message.payload ->> 'recipient_id')::uuid AS "bot_id!",
            message.payload ->> 'text' AS "text!", outcome.type AS "outcome?", outcome.reason, EXISTS (
                SELECT 1 FROM tool_approvals AS approval
                WHERE approval.request_id = request.id
                    AND approval.approved IS NULL AND approval.expires_at > now()
            ) AS "awaiting_approval!"
        FROM events AS message
        LEFT JOIN users ON users.id = (message.payload ->> 'user_id')::uuid
        LEFT JOIN LATERAL (
            SELECT id FROM events
            WHERE causation_id = coalesce((message.payload ->> 'sent_as')::uuid, message.id) AND type = $5
            ORDER BY id LIMIT 1
        ) AS request ON true
        LEFT JOIN LATERAL (
            SELECT type, payload ->> 'reason' AS reason FROM events
            WHERE causation_id = request.id AND type = ANY($6) ORDER BY occurred_at DESC, id DESC LIMIT 1
        ) AS outcome ON true
        WHERE message.type = $4 AND message.payload ->> 'bot_id' = $1::uuid::text
            AND message.payload ->> 'conversation_key' = $2
            AND message.payload ->> 'team_id' = $3::uuid::text
            AND (message.payload ->> 'recipient_id')::uuid = ANY($7)
            AND ($8::uuid IS NULL OR message.id < $8)
        ORDER BY message.id DESC LIMIT $9"#,
        page.thread.leader_id,
        page.thread.conversation_key,
        page.thread.team_id,
        TeamMessageReceived::NAME,
        BotTurnRequested::NAME,
        &TURN_OUTCOMES as &[&str],
        page.bot_ids,
        page.before,
        page.limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_openings(db: &Db, page: &ThreadPage<'_>) -> Result<Vec<ThreadMessage>> {
    let query = query_as!(
        ThreadMessage,
        r#"SELECT opening.id, opening.occurred_at, opening.id AS message_id, users.email AS "email?",
            (opening.payload ->> 'bot_id')::uuid AS "bot_id!", opening.payload ->> 'text' AS "text!",
            $5::text AS outcome, NULL::text AS reason, false AS "awaiting_approval!"
        FROM events AS opening
        LEFT JOIN users ON users.id = (opening.payload ->> 'user_id')::uuid
        WHERE opening.type = $4 AND opening.id IN (
            SELECT origin_event_id FROM bot_task_batches
            WHERE bot_id = $1 AND conversation_key = $2 AND team_id = $3
        ) AND NOT EXISTS (
            SELECT 1 FROM events AS message
            WHERE message.type = $6 AND message.payload ->> 'bot_id' = $1::uuid::text
                AND message.payload ->> 'conversation_key' = $2
                AND message.payload ->> 'sent_as' = opening.id::text
        ) AND ($7::uuid IS NULL OR opening.id < $7)
        ORDER BY opening.id DESC LIMIT $8"#,
        page.thread.leader_id,
        page.thread.conversation_key,
        page.thread.team_id,
        ApiMessageReceived::NAME,
        BotTurnCompleted::NAME,
        TeamMessageReceived::NAME,
        page.before,
        page.limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_replies(db: &Db, page: &ThreadPage<'_>) -> Result<Vec<ThreadReply>> {
    let query = query_as!(
        ThreadReply,
        r#"WITH messages AS (
            SELECT id, payload FROM events
            WHERE type = $4 AND payload ->> 'bot_id' = $1::uuid::text
                AND payload ->> 'conversation_key' = $2 AND payload ->> 'team_id' = $3::uuid::text
        ), origins AS (
            SELECT origin_event_id::text AS id FROM bot_task_batches
            WHERE bot_id = $1 AND conversation_key = $2 AND team_id = $3
            UNION
            SELECT payload ->> 'sent_as' FROM messages WHERE payload ->> 'sent_as' IS NOT NULL
        ), replies AS (
            SELECT id, occurred_at, payload, NULL::uuid AS reply_to FROM events
            WHERE type = $5 AND payload ->> 'bot_id' = $1::uuid::text AND payload ->> 'conversation_key' = $2
                AND payload ->> 'origin_event_id' IN (SELECT id FROM origins)
            UNION ALL
            SELECT reply.id, reply.occurred_at, reply.payload, messages.id
            FROM messages JOIN events AS reply ON reply.type = $5
                AND reply.payload ->> 'bot_id' = messages.payload ->> 'recipient_id'
                AND reply.payload ->> 'conversation_key'
                    = $2 || ':' || $1::uuid::text || ':bot:' || (messages.payload ->> 'recipient_id')
                AND reply.payload ->> 'origin_event_id' = messages.id::text
        )
        SELECT id AS "id!", occurred_at AS "occurred_at!", (payload ->> 'bot_id')::uuid AS "bot_id!",
            NULL::uuid AS asker_id, reply_to, payload ->> 'text' AS "text!", false AS "failed!"
        FROM replies
        WHERE payload ->> 'silent' = 'false' AND (payload ->> 'bot_id')::uuid = ANY($6)
            AND ($7::uuid IS NULL OR id < $7)
        ORDER BY id DESC LIMIT $8"#,
        page.thread.leader_id,
        page.thread.conversation_key,
        page.thread.team_id,
        TeamMessageReceived::NAME,
        BotTurnCompleted::NAME,
        page.bot_ids,
        page.before,
        page.limit
    );
    Ok(query.fetch_all(db).await?)
}
