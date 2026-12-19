import sqlite3
import sys
import time
from contextlib import closing
from datetime import UTC, datetime
from typing import Annotated, Literal
from uuid import UUID

from pydantic import AwareDatetime, BaseModel, ConfigDict, Field, StringConstraints, TypeAdapter

ROW_LIMIT = 50
RESULT_BYTES = 12_000
SNAPSHOT_BYTES = 32 * 1024 * 1024
SQL_SECONDS = 1
FUNCTIONS = frozenset(
    [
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
    ]
)


class MemoryQuery(BaseModel):
    model_config = ConfigDict(extra="forbid")

    sql: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=4096)]
    conversation_id: Annotated[str | None, Field(max_length=100)] = None
    since: Annotated[AwareDatetime | None, Field(description="Include messages from this time.")] = None
    before: Annotated[AwareDatetime | None, Field(description="Exclude messages from this time.")] = None


class MessageRow(BaseModel):
    id: UUID
    conversation_id: str
    position: int
    role: Literal["request", "response"]
    text: str
    occurred_at: datetime


class ReactionRow(BaseModel):
    message_id: UUID
    actor_id: str
    emoji: str
    added: bool
    occurred_at: datetime


class MemoryDescription(BaseModel):
    messages: list[str]
    reactions: list[str]
    row_limit: int = ROW_LIMIT
    dialect: str = "SQLite, UTC ISO timestamps"
    relationship: str = "reactions.message_id = messages.id. Each change is a row (added 1, removed 0)."


class MemoryResult(BaseModel):
    model_config = ConfigDict(allow_inf_nan=False)

    columns: list[str] = Field(default_factory=list)
    rows: list[list[str | int | float | None]] = Field(default_factory=list)
    truncated: bool = False
    error: str | None = None


def _columns(model: type[BaseModel]) -> list[str]:
    return [
        f"{name} {'INTEGER' if field.annotation in (int, bool) else 'TEXT'}"
        for name, field in model.model_fields.items()
    ]


def describe() -> MemoryDescription:
    return MemoryDescription(messages=_columns(model=MessageRow), reactions=_columns(model=ReactionRow))


def _authorize(
    action: int, table: str | None, name: str | None, database: str | None, source: str | None
) -> int:
    allowed = (
        action == sqlite3.SQLITE_SELECT
        or (action == sqlite3.SQLITE_READ and table in ("messages", "reactions"))
        or (action == sqlite3.SQLITE_FUNCTION and name in FUNCTIONS)
    )
    return sqlite3.SQLITE_OK if allowed else sqlite3.SQLITE_DENY


def _load(connection: sqlite3.Connection) -> None:
    schema = describe()
    connection.execute("CREATE TABLE messages (" + ", ".join(schema.messages) + ")")
    connection.execute("CREATE TABLE reactions (" + ", ".join(schema.reactions) + ")")
    connection.execute("CREATE UNIQUE INDEX messages_id ON messages(id)")
    connection.execute("CREATE INDEX reactions_message ON reactions(message_id)")
    records = TypeAdapter(MessageRow | ReactionRow)
    for line in sys.stdin.buffer:
        record = records.validate_json(line)
        values = tuple(
            value.astimezone(UTC).isoformat(timespec="microseconds")
            if isinstance(value, datetime)
            else str(value)
            if isinstance(value, UUID)
            else value
            for value in record.model_dump().values()
        )
        if isinstance(record, MessageRow):
            connection.execute("INSERT INTO messages VALUES (?, ?, ?, ?, ?, ?)", values)
        else:
            connection.execute("INSERT INTO reactions VALUES (?, ?, ?, ?, ?)", values)


def _select(connection: sqlite3.Connection, sql: str) -> MemoryResult:
    connection.execute("PRAGMA query_only = ON")
    connection.setlimit(sqlite3.SQLITE_LIMIT_COLUMN, 24)
    connection.setlimit(sqlite3.SQLITE_LIMIT_LENGTH, 1024 * 1024)
    connection.setlimit(sqlite3.SQLITE_LIMIT_EXPR_DEPTH, 50)
    connection.setlimit(sqlite3.SQLITE_LIMIT_COMPOUND_SELECT, 8)
    connection.setlimit(sqlite3.SQLITE_LIMIT_LIKE_PATTERN_LENGTH, 256)
    connection.setlimit(sqlite3.SQLITE_LIMIT_VDBE_OP, 25000)
    connection.set_authorizer(_authorize)
    deadline = time.monotonic() + SQL_SECONDS
    connection.set_progress_handler(lambda: int(time.monotonic() > deadline), 1000)
    cursor = connection.execute(sql)
    if cursor.description is None:
        return MemoryResult(error="Use one read-only SELECT.")

    result = MemoryResult(columns=[column[0] for column in cursor.description])
    for row in cursor:
        if len(result.rows) == ROW_LIMIT:
            result.truncated = True
            break
        if any(isinstance(value, bytes) for value in row):
            return MemoryResult(error="Select text or numeric values only.")
        result.rows.append(list(row))
        if len(result.model_dump_json().encode()) > RESULT_BYTES:
            result.rows.pop()
            result.truncated = True
            break
    return result


def _run() -> MemoryResult:
    query = MemoryQuery.model_validate_json(sys.stdin.buffer.readline())
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("PRAGMA hard_heap_limit = 134217728")
        connection.execute("PRAGMA temp_store = MEMORY")
        connection.setconfig(sqlite3.SQLITE_DBCONFIG_DEFENSIVE, True)
        connection.setconfig(sqlite3.SQLITE_DBCONFIG_TRUSTED_SCHEMA, False)
        _load(connection=connection)
        connection.commit()
        try:
            return _select(connection=connection, sql=query.sql)
        except (sqlite3.Error, ValueError, OverflowError) as error:
            return MemoryResult(error=str(error)[:300])


if __name__ == "__main__":
    sys.stdout.write(_run().model_dump_json())
