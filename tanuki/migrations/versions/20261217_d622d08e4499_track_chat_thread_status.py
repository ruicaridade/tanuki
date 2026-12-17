from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "d622d08e4499"
down_revision: str | None = "e78c2a3a0a15"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column(
        "dashboard_threads",
        sa.Column(
            "status",
            sa.Enum(
                "WORKING", "NEEDS_INPUT", "DONE", "FAILED", "IDLE", name="threadstatus", native_enum=False
            ),
            nullable=False,
            server_default="IDLE",
        ),
    )
    op.alter_column("dashboard_threads", "status", server_default=None)
    op.execute("""
        UPDATE dashboard_threads AS thread
        SET status = CASE WHEN outcome.id IS NULL THEN 'WORKING' ELSE 'IDLE' END,
            updated_at = greatest(thread.updated_at, outcome.occurred_at)
        FROM events AS request
        LEFT JOIN events AS outcome ON outcome.causation_id = request.id
            AND outcome.type IN ('bot.turn.completed', 'bot.turn.failed', 'bot.turn.skipped')
        WHERE NOT thread.archived
          AND request.type = 'bot.turn.requested'
          AND request.causation_id = thread.last_message_id
    """)
    op.create_index(
        "ix_dashboard_threads_active_time",
        "dashboard_threads",
        ["updated_at"],
        unique=False,
        postgresql_where=sa.text("archived IS FALSE"),
    )


def downgrade() -> None:
    op.drop_index(
        "ix_dashboard_threads_active_time",
        table_name="dashboard_threads",
        postgresql_where=sa.text("archived IS FALSE"),
    )
    op.drop_column("dashboard_threads", "status")
