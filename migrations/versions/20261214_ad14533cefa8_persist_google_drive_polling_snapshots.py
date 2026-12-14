from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision: str = "ad14533cefa8"
down_revision: str | None = "e2804e3ebf46"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "google_drive_snapshots",
        sa.Column("connection_id", sa.Uuid(), nullable=False),
        sa.Column("target_id", sa.String(length=200), nullable=False),
        sa.Column("checked_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("subscription_ids", postgresql.ARRAY(sa.Uuid()), nullable=False),
        sa.Column("files", postgresql.JSONB(astext_type=sa.Text()), nullable=False),
        sa.PrimaryKeyConstraint("connection_id", "target_id", name=op.f("pk_google_drive_snapshots")),
    )


def downgrade() -> None:
    op.drop_table("google_drive_snapshots")
