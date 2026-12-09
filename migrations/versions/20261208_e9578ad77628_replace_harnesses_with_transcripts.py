from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision: str = "e9578ad77628"
down_revision: str | None = "bffc93bac7f8"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

REMOVED_HANDLERS = (
    "bots.create_harness",
    "bots.update_harness",
    "bots.watch_harness",
    "bots.watch_memory",
    "bots.delete_harness",
    "bots.reconcile_harnesses",
    "skills.publish_skills",
)
REMOVED_EVENTS = ("bot.harness.requested", "bot.memory.requested")


def upgrade() -> None:
    op.create_table(
        "bot_sessions",
        sa.Column("id", sa.String(length=100), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("memory_actor_id", sa.String(length=100), nullable=False),
        sa.Column("context", postgresql.JSONB(), server_default=sa.text("'[]'::jsonb"), nullable=False),
        sa.Column("workspace_id", sa.String(length=100), nullable=True),
        sa.Column("created_at", sa.DateTime(timezone=True), server_default=sa.text("now()"), nullable=False),
        sa.Column("updated_at", sa.DateTime(timezone=True), server_default=sa.text("now()"), nullable=False),
        sa.ForeignKeyConstraint(
            ["bot_id"], ["bots.id"], name=op.f("fk_bot_sessions_bot_id_bots"), ondelete="CASCADE"
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_bot_sessions")),
    )
    op.create_index(
        "ix_bot_sessions_bot_id_memory_actor_id", "bot_sessions", ["bot_id", "memory_actor_id"], unique=False
    )
    op.create_table(
        "memory_messages",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("session_id", sa.String(length=100), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("memory_actor_id", sa.String(length=100), nullable=False),
        sa.Column("position", sa.Integer(), nullable=False),
        sa.Column(
            "role",
            sa.Enum("REQUEST", "RESPONSE", name="transcriptrole", native_enum=False, length=16),
            nullable=False,
        ),
        sa.Column("text", sa.Text(), nullable=False),
        sa.Column("message", postgresql.JSONB(), nullable=False),
        sa.Column(
            "search",
            postgresql.TSVECTOR(),
            sa.Computed("to_tsvector('english', text)", persisted=True),
            nullable=False,
        ),
        sa.Column("created_at", sa.DateTime(timezone=True), server_default=sa.text("now()"), nullable=False),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_memory_messages")),
        sa.UniqueConstraint("session_id", "position", name=op.f("uq_memory_messages_session_id")),
    )
    op.create_index(
        "ix_memory_messages_bot_id_memory_actor_id",
        "memory_messages",
        ["bot_id", "memory_actor_id"],
        unique=False,
    )
    op.create_index(
        "ix_memory_messages_search", "memory_messages", ["search"], unique=False, postgresql_using="gin"
    )
    op.create_table(
        "browser_sessions",
        sa.Column("session_id", sa.String(length=100), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("browser_id", sa.String(length=100), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), server_default=sa.text("now()"), nullable=False),
        sa.Column("updated_at", sa.DateTime(timezone=True), server_default=sa.text("now()"), nullable=False),
        sa.PrimaryKeyConstraint("session_id", name=op.f("pk_browser_sessions")),
    )
    op.create_index(op.f("ix_browser_sessions_bot_id"), "browser_sessions", ["bot_id"], unique=False)
    op.drop_column("bots", "failure_reason")
    op.drop_column("bots", "status")
    op.drop_column("bots", "harness_id")
    op.drop_column("bots", "memory_id")
    op.drop_column("bots", "memory_arn")
    op.drop_column("bots", "harness_arn")
    op.drop_column("bots", "harness_version")
    op.execute(
        "UPDATE bots SET config = jsonb_set(config, '{builtin_tools}', (SELECT coalesce(jsonb_agg(tool), "
        "'[]'::jsonb) FROM jsonb_array_elements_text(config -> 'builtin_tools') AS tool "
        "WHERE tool <> 'retrieve_context')) WHERE config ? 'builtin_tools'"
    )
    op.execute("UPDATE events SET payload = payload - 'harness_changed' WHERE type = 'bot.updated'")
    op.execute("UPDATE events SET payload = payload - 'harness_id' - 'memory_id' WHERE type = 'bot.deleted'")
    op.execute(
        sa.text("DELETE FROM invocations WHERE handler IN :handlers").bindparams(
            sa.bindparam("handlers", value=REMOVED_HANDLERS, expanding=True)
        )
    )
    op.execute(
        sa.text("DELETE FROM events WHERE type IN :types").bindparams(
            sa.bindparam("types", value=REMOVED_EVENTS, expanding=True)
        )
    )


def downgrade() -> None:
    op.add_column("bots", sa.Column("harness_version", sa.VARCHAR(length=8), nullable=True))
    op.add_column("bots", sa.Column("harness_arn", sa.VARCHAR(length=200), nullable=True))
    op.add_column("bots", sa.Column("memory_arn", sa.VARCHAR(length=200), nullable=True))
    op.add_column("bots", sa.Column("memory_id", sa.VARCHAR(length=100), nullable=True))
    op.add_column("bots", sa.Column("harness_id", sa.VARCHAR(length=64), nullable=True))
    op.add_column(
        "bots",
        sa.Column("status", sa.VARCHAR(length=16), server_default=sa.text("'CREATING'"), nullable=False),
    )
    op.add_column("bots", sa.Column("failure_reason", sa.TEXT(), nullable=True))
    op.drop_index(op.f("ix_browser_sessions_bot_id"), table_name="browser_sessions")
    op.drop_table("browser_sessions")
    op.drop_index("ix_memory_messages_search", table_name="memory_messages", postgresql_using="gin")
    op.drop_index("ix_memory_messages_bot_id_memory_actor_id", table_name="memory_messages")
    op.drop_table("memory_messages")
    op.drop_index("ix_bot_sessions_bot_id_memory_actor_id", table_name="bot_sessions")
    op.drop_table("bot_sessions")
