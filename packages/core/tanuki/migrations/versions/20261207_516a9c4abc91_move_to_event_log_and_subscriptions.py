from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision: str = "516a9c4abc91"
down_revision: str | None = "bb7f4dbeeb40"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.drop_index("ix_deliveries_bot_id_conversation_key", table_name="deliveries")
    op.drop_index("ix_deliveries_status_available_at", table_name="deliveries")
    op.drop_table("deliveries")
    op.drop_table("events")
    op.drop_constraint("fk_slack_apps_bot_id_bots", "slack_apps", type_="foreignkey")
    op.create_table(
        "events",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("type", sa.String(length=100), nullable=False),
        sa.Column("key", sa.String(length=300), nullable=False),
        sa.Column("payload", postgresql.JSONB(astext_type=sa.Text()), nullable=False),
        sa.Column("occurred_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("causation_id", sa.Uuid(), nullable=True),
        sa.Column("correlation_id", sa.Uuid(), nullable=False),
        sa.Column("trace_parent", sa.String(length=64), nullable=True),
        sa.Column("hops", sa.Integer(), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_events")),
        sa.UniqueConstraint("key", name=op.f("uq_events_key")),
    )
    op.create_index("ix_events_causation_id", "events", ["causation_id"], unique=False)
    op.create_index("ix_events_correlation_id", "events", ["correlation_id"], unique=False)
    op.create_index("ix_events_occurred_at", "events", ["occurred_at"], unique=False)
    op.create_table(
        "invocations",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("event_id", sa.Uuid(), nullable=False),
        sa.Column("handler", sa.String(length=200), nullable=False),
        sa.Column(
            "status",
            sa.Enum(
                "PENDING", "RUNNING", "DONE", "FAILED", name="invocationstatus", native_enum=False, length=16
            ),
            nullable=False,
        ),
        sa.Column("attempts", sa.Integer(), nullable=False),
        sa.Column("max_attempts", sa.Integer(), nullable=False),
        sa.Column("available_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("lease_expires_at", sa.DateTime(timezone=True), nullable=True),
        sa.Column("failure_reason", sa.Text(), nullable=True),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("updated_at", sa.DateTime(timezone=True), nullable=False),
        sa.ForeignKeyConstraint(
            ["event_id"], ["events.id"], name=op.f("fk_invocations_event_id_events"), ondelete="CASCADE"
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_invocations")),
        sa.UniqueConstraint("event_id", "handler", name=op.f("uq_invocations_event_id")),
    )
    op.create_index(
        "ix_invocations_status_available_at", "invocations", ["status", "available_at"], unique=False
    )
    op.create_table(
        "invocation_keys",
        sa.Column("invocation_id", sa.Uuid(), nullable=False),
        sa.Column("key", sa.String(length=300), nullable=False),
        sa.Column("limit", sa.Integer(), nullable=False),
        sa.ForeignKeyConstraint(
            ["invocation_id"],
            ["invocations.id"],
            name=op.f("fk_invocation_keys_invocation_id_invocations"),
            ondelete="CASCADE",
        ),
        sa.PrimaryKeyConstraint("invocation_id", "key", name=op.f("pk_invocation_keys")),
    )
    op.create_index("ix_invocation_keys_key", "invocation_keys", ["key"], unique=False)
    op.create_table(
        "subscriptions",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("event_type", sa.String(length=100), nullable=False),
        sa.Column("filter", postgresql.JSONB(astext_type=sa.Text()), nullable=False),
        sa.Column("instruction", sa.Text(), nullable=True),
        sa.Column(
            "delivery",
            sa.Enum("ORIGIN", "NONE", name="turndelivery", native_enum=False, length=16),
            nullable=False,
        ),
        sa.Column("created_by", sa.String(length=100), nullable=False),
        sa.Column("expires_at", sa.DateTime(timezone=True), nullable=True),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
        sa.ForeignKeyConstraint(
            ["bot_id"], ["bots.id"], name=op.f("fk_subscriptions_bot_id_bots"), ondelete="CASCADE"
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_subscriptions")),
    )
    op.create_index("ix_subscriptions_event_type", "subscriptions", ["event_type"], unique=False)


def downgrade() -> None:
    op.drop_index("ix_subscriptions_event_type", table_name="subscriptions")
    op.drop_table("subscriptions")
    op.drop_index("ix_invocation_keys_key", table_name="invocation_keys")
    op.drop_table("invocation_keys")
    op.drop_index("ix_invocations_status_available_at", table_name="invocations")
    op.drop_table("invocations")
    op.drop_index("ix_events_occurred_at", table_name="events")
    op.drop_index("ix_events_correlation_id", table_name="events")
    op.drop_index("ix_events_causation_id", table_name="events")
    op.drop_table("events")
    op.execute(
        "DELETE FROM slack_apps WHERE NOT EXISTS (SELECT 1 FROM bots WHERE bots.id = slack_apps.bot_id)"
    )
    op.create_foreign_key(
        "fk_slack_apps_bot_id_bots", "slack_apps", "bots", ["bot_id"], ["id"], ondelete="CASCADE"
    )
    op.create_table(
        "events",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("type", sa.String(length=64), nullable=False),
        sa.Column("key", sa.String(length=200), nullable=False),
        sa.Column("payload", postgresql.JSONB(astext_type=sa.Text()), nullable=False),
        sa.Column("received_at", sa.DateTime(timezone=True), nullable=False),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_events")),
        sa.UniqueConstraint("key", name=op.f("uq_events_key")),
    )
    op.create_table(
        "deliveries",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("event_id", sa.Uuid(), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("slack_app_id", sa.Uuid(), nullable=False),
        sa.Column(
            "reason",
            sa.Enum("MENTION", "DIRECT", "THREAD", name="deliveryreason", native_enum=False, length=16),
            nullable=False,
        ),
        sa.Column(
            "status",
            sa.Enum(
                "PENDING",
                "RUNNING",
                "ANSWERED",
                "SILENT",
                "FAILED",
                name="deliverystatus",
                native_enum=False,
                length=16,
            ),
            nullable=False,
        ),
        sa.Column("conversation_key", sa.String(length=128), nullable=False),
        sa.Column("from_bot", sa.Boolean(), nullable=False),
        sa.Column("attempts", sa.Integer(), nullable=False),
        sa.Column("available_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("lease_expires_at", sa.DateTime(timezone=True), nullable=True),
        sa.Column("reply_ts", sa.String(length=32), nullable=True),
        sa.Column("failure_reason", sa.Text(), nullable=True),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("updated_at", sa.DateTime(timezone=True), nullable=False),
        sa.ForeignKeyConstraint(
            ["bot_id"], ["bots.id"], name=op.f("fk_deliveries_bot_id_bots"), ondelete="CASCADE"
        ),
        sa.ForeignKeyConstraint(
            ["event_id"], ["events.id"], name=op.f("fk_deliveries_event_id_events"), ondelete="CASCADE"
        ),
        sa.ForeignKeyConstraint(
            ["slack_app_id"],
            ["slack_apps.id"],
            name=op.f("fk_deliveries_slack_app_id_slack_apps"),
            ondelete="CASCADE",
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_deliveries")),
        sa.UniqueConstraint("event_id", "bot_id", name=op.f("uq_deliveries_event_id")),
    )
    op.create_index(
        "ix_deliveries_bot_id_conversation_key", "deliveries", ["bot_id", "conversation_key"], unique=False
    )
    op.create_index(
        "ix_deliveries_status_available_at", "deliveries", ["status", "available_at"], unique=False
    )
    op.add_column("deliveries", sa.Column("actor_id", sa.String(length=100), nullable=False))
