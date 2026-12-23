use std::time::{Duration, Instant};

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::config::DbConfig;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, params};
use serde_json::Value;
use tanuki::error::Unexpected;
use tanuki::prelude::*;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::functions::replace_quadratic;
use crate::models::{Message, Reaction};
use crate::schema::SelectStatement;

pub const SNAPSHOT_BYTES: i64 = 32 * 1024 * 1024;
const ROW_LIMIT: usize = 50;
const RESULT_BYTES: usize = 12_000;
const CONCURRENCY: usize = 2;
const PATIENCE: Duration = Duration::from_secs(1);
const INSTRUCTIONS_BETWEEN_CHECKS: i32 = 10;
const MEMORY_BYTES: i64 = 256 * 1024 * 1024;
const LIMITS: [(Limit, i32); 6] = [
    (Limit::SQLITE_LIMIT_COLUMN, 24),
    (Limit::SQLITE_LIMIT_LENGTH, 1024 * 1024),
    (Limit::SQLITE_LIMIT_EXPR_DEPTH, 50),
    (Limit::SQLITE_LIMIT_COMPOUND_SELECT, 8),
    (Limit::SQLITE_LIMIT_LIKE_PATTERN_LENGTH, 256),
    (Limit::SQLITE_LIMIT_VDBE_OP, 25_000),
];
const TABLES: [&str; 2] = ["messages", "reactions"];
const MESSAGES: [&str; 7] = [
    "id TEXT",
    "conversation_id TEXT",
    "position INTEGER",
    "role TEXT",
    "said_by TEXT",
    "text TEXT",
    "occurred_at TEXT",
];
const REACTIONS: [&str; 5] =
    ["message_id TEXT", "actor_id TEXT", "emoji TEXT", "added INTEGER", "occurred_at TEXT"];
const FUNCTIONS: &[&str] = &[
    "abs",
    "avg",
    "coalesce",
    "count",
    "date",
    "datetime",
    "dense_rank",
    "first_value",
    "glob",
    "group_concat",
    "ifnull",
    "instr",
    "julianday",
    "lag",
    "last_value",
    "lead",
    "length",
    "like",
    "lower",
    "ltrim",
    "max",
    "min",
    "nullif",
    "rank",
    "replace",
    "round",
    "row_number",
    "rtrim",
    "strftime",
    "substr",
    "substring",
    "sum",
    "time",
    "total",
    "trim",
    "typeof",
    "unixepoch",
    "upper",
];

pub struct Snapshot {
    pub messages: Vec<Message>,
    pub reactions: Vec<Reaction>,
}

#[schema]
pub struct MemoryDescription {
    pub messages: Vec<String>,
    pub reactions: Vec<String>,
    pub row_limit: usize,
    pub dialect: String,
    pub relationship: String,
}

impl Default for MemoryDescription {
    fn default() -> Self {
        Self {
            messages: MESSAGES.map(str::to_owned).into(),
            reactions: REACTIONS.map(str::to_owned).into(),
            row_limit: ROW_LIMIT,
            dialect: "SQLite, UTC ISO timestamps".to_owned(),
            relationship: "reactions.message_id = messages.id. \
                Each change is a row (added 1, removed 0). \
                messages.said_by is PERSON, BOT or null when neither is certain."
                .to_owned(),
        }
    }
}

#[schema]
#[derive(Default)]
pub struct MemoryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub truncated: bool,
    pub error: Option<String>,
}

impl MemoryResult {
    pub fn refused(reason: impl Into<String>) -> Self {
        Self { error: Some(reason.into()), ..Self::default() }
    }
}

pub struct SnapshotReader {
    slots: Arc<Semaphore>,
}

impl Default for SnapshotReader {
    fn default() -> Self {
        Self { slots: Arc::new(Semaphore::new(CONCURRENCY)) }
    }
}

impl SnapshotReader {
    pub async fn slot(&self) -> Result<OwnedSemaphorePermit> {
        Ok(self.slots.clone().acquire_owned().await.map_err(Unexpected::new)?)
    }

    pub async fn read(
        &self,
        slot: OwnedSemaphorePermit,
        snapshot: Snapshot,
        sql: SelectStatement,
    ) -> Result<MemoryResult> {
        let read = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            snapshot.select(&sql)
        });

        Ok(read.await?.unwrap_or_else(|error| match error.sqlite_error_code() {
            Some(ErrorCode::OperationInterrupted) => {
                MemoryResult::refused("Query timed out. Narrow the conversation or date range.")
            }
            Some(ErrorCode::OutOfMemory) => {
                MemoryResult::refused("Query needs too much memory. Narrow the conversation or date range.")
            }
            _ => MemoryResult::refused(error.to_string()),
        }))
    }
}

impl Snapshot {
    fn select(self, sql: &str) -> rusqlite::Result<MemoryResult> {
        let mut connection = Connection::open_in_memory()?;
        self.load(&mut connection)?;
        restrict(&connection)?;

        let mut statement = connection.prepare(sql)?;
        let columns = statement.column_names().into_iter().map(str::to_owned).collect::<Vec<_>>();
        let width = columns.len();

        if width == 0 {
            return Ok(MemoryResult::refused("Use one read-only SELECT."));
        }

        let mut result = MemoryResult { columns, ..MemoryResult::default() };
        let mut rows = statement.query([])?;

        while let Some(row) = rows.next()? {
            let mut values = Vec::with_capacity(width);

            for column in 0..width {
                values.push(match row.get_ref(column)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(number) => number.into(),
                    ValueRef::Real(number) => number.into(),
                    ValueRef::Text(text) => String::from_utf8_lossy(text).into(),
                    ValueRef::Blob(_) => {
                        return Ok(MemoryResult::refused("Select text or numeric values only."));
                    }
                });
            }

            result.rows.push(values);

            if result.rows.len() > ROW_LIMIT || size(&result) > RESULT_BYTES {
                result.rows.pop();
                result.truncated = true;
                break;
            }
        }

        Ok(result)
    }

    fn load(self, connection: &mut Connection) -> rusqlite::Result<()> {
        connection.execute_batch(&format!(
            "PRAGMA hard_heap_limit = {MEMORY_BYTES};
            PRAGMA temp_store = MEMORY;
            CREATE TABLE messages ({});
            CREATE TABLE reactions ({});",
            MESSAGES.join(", "),
            REACTIONS.join(", ")
        ))?;

        let loading = connection.transaction()?;
        {
            let mut insert = loading.prepare("INSERT INTO messages VALUES (?, ?, ?, ?, ?, ?, ?)")?;

            for message in self.messages {
                insert.execute(params![
                    message.id.to_string(),
                    message.session_id,
                    message.position,
                    message.role.to_string(),
                    message.said_by.map(|speaker| speaker.to_string()),
                    message.text,
                    moment(message.created_at),
                ])?;
            }

            let mut insert = loading.prepare("INSERT INTO reactions VALUES (?, ?, ?, ?, ?)")?;

            for reaction in self.reactions {
                insert.execute(params![
                    reaction.message_id.to_string(),
                    reaction.actor_id,
                    reaction.emoji,
                    reaction.added,
                    moment(reaction.occurred_at),
                ])?;
            }
        }
        loading.execute_batch(
            "CREATE UNIQUE INDEX messages_id ON messages (id);
            CREATE INDEX reactions_message ON reactions (message_id);",
        )?;
        loading.commit()
    }
}

fn restrict(connection: &Connection) -> rusqlite::Result<()> {
    connection.pragma_update(None, "query_only", true)?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;

    for (limit, value) in LIMITS {
        connection.set_limit(limit, value)?;
    }

    replace_quadratic(connection)?;

    let deadline = Instant::now() + PATIENCE;
    connection.authorizer(Some(authorize))?;
    connection.progress_handler(INSTRUCTIONS_BETWEEN_CHECKS, Some(move || Instant::now() > deadline))
}

fn authorize(context: AuthContext<'_>) -> Authorization {
    let allowed = match context.action {
        AuthAction::Select => true,
        AuthAction::Read { table_name, .. } => TABLES.contains(&table_name),
        AuthAction::Function { function_name } => FUNCTIONS.contains(&function_name),
        _ => false,
    };

    if allowed { Authorization::Allow } else { Authorization::Deny }
}

fn moment(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Micros, false)
}

fn size(result: &MemoryResult) -> usize {
    serde_json::to_string(result).map_or(usize::MAX, |text| text.len())
}
