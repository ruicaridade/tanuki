from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "64d2ad72535d"
down_revision: str | None = "fc35db4f8cdb"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "dashboard_threads",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("user_id", sa.Uuid(), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("title", sa.String(length=100), nullable=False),
        sa.Column("archived", sa.Boolean(), nullable=False),
        sa.Column("last_message_id", sa.Uuid(), nullable=False),
        sa.Column("updated_at", sa.DateTime(timezone=True), nullable=False),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_dashboard_threads")),
    )
    op.create_index(op.f("ix_dashboard_threads_bot_id"), "dashboard_threads", ["bot_id"], unique=False)
    op.create_index(
        "ix_dashboard_threads_inbox",
        "dashboard_threads",
        ["user_id", "archived", "last_message_id"],
        unique=False,
    )


def downgrade() -> None:
    op.drop_index("ix_dashboard_threads_inbox", table_name="dashboard_threads")
    op.drop_index(op.f("ix_dashboard_threads_bot_id"), table_name="dashboard_threads")
    op.drop_table("dashboard_threads")
