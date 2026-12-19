from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects.postgresql import JSONB

revision: str = "8048cb448b18"
down_revision: str | None = "64d2ad72535d"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("dashboard_workflows", sa.Column("draft", JSONB(), nullable=True))


def downgrade() -> None:
    op.execute("DELETE FROM dashboard_workflows WHERE draft IS NOT NULL")
    op.drop_column("dashboard_workflows", "draft")
