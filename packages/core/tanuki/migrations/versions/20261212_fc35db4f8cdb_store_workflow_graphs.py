from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects.postgresql import JSONB

revision: str = "fc35db4f8cdb"
down_revision: str | None = "0ea4aade9881"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("dashboard_workflows", sa.Column("graph", JSONB(), nullable=True))


def downgrade() -> None:
    op.drop_column("dashboard_workflows", "graph")
