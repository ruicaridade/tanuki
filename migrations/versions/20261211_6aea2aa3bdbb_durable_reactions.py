from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "6aea2aa3bdbb"
down_revision: str | None = "dd4ee5366bc4"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "event_keys",
        sa.Column("key", sa.String(length=300), nullable=False),
        sa.PrimaryKeyConstraint("key", name=op.f("pk_event_keys")),
    )
    op.create_table(
        "event_reactions",
        sa.Column("event_id", sa.Uuid(), nullable=False),
        sa.Column("hook", sa.String(), nullable=False),
        sa.Column("correlation_id", sa.Uuid(), nullable=False),
        sa.Column("queue", sa.String(), nullable=False),
        sa.Column("partition", sa.String(), nullable=True),
        sa.Column("operation_id", sa.Uuid(), nullable=True),
        sa.Column("failure_id", sa.Uuid(), nullable=True),
        sa.ForeignKeyConstraint(["event_id"], ["events.id"], name=op.f("fk_event_reactions_event_id_events")),
        sa.PrimaryKeyConstraint("event_id", "hook", name=op.f("pk_event_reactions")),
        sa.UniqueConstraint("failure_id", name=op.f("uq_event_reactions_failure_id")),
    )
    op.create_index("ix_event_reactions_chain", "event_reactions", ["correlation_id"], unique=False)
    op.create_index("ix_event_reactions_partition", "event_reactions", ["queue", "partition"], unique=False)
    op.create_table(
        "turn_checkpoints",
        sa.Column("request_id", sa.Uuid(), nullable=False),
        sa.Column("step", sa.String(), nullable=False),
        sa.Column("operation_id", sa.Uuid(), nullable=True),
        sa.Column("result", sa.String(), nullable=True),
        sa.ForeignKeyConstraint(
            ["request_id"],
            ["events.id"],
            name=op.f("fk_turn_checkpoints_request_id_events"),
            ondelete="CASCADE",
        ),
        sa.PrimaryKeyConstraint("request_id", "step", name=op.f("pk_turn_checkpoints")),
    )
    op.execute("INSERT INTO event_keys (key) SELECT key FROM events")
    op.execute("""
        DO $$
        BEGIN
            IF to_regclass('dbos.workflow_status') IS NOT NULL THEN
                INSERT INTO event_reactions (event_id, hook, correlation_id, queue, partition)
                SELECT events.id, substr(workflow_uuid, 38), events.correlation_id,
                       queue_name, queue_partition_key
                FROM dbos.workflow_status
                JOIN events ON events.id::text = left(workflow_uuid, 36)
                WHERE name = 'tanuki.react' AND status IN ('ENQUEUED', 'PENDING', 'DELAYED')
                ON CONFLICT DO NOTHING;
            END IF;
        END $$""")
    op.create_index(
        "ix_events_conversation",
        "events",
        [
            "type",
            sa.literal_column("(payload ->> 'bot_id')"),
            sa.literal_column("(payload ->> 'conversation_key')"),
            "occurred_at",
            "id",
        ],
        unique=False,
    )


def downgrade() -> None:
    op.drop_index("ix_events_conversation", table_name="events")
    op.drop_table("turn_checkpoints")
    op.drop_index("ix_event_reactions_partition", table_name="event_reactions")
    op.drop_index("ix_event_reactions_chain", table_name="event_reactions")
    op.drop_table("event_reactions")
    op.drop_table("event_keys")
