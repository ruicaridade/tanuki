from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision: str = "0ea4aade9881"
down_revision: str | None = "6aea2aa3bdbb"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "dashboard_workflows",
        sa.Column("subscription_id", sa.Uuid(), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("title", sa.String(length=90), nullable=False),
        sa.Column("positions", postgresql.ARRAY(sa.Integer()), nullable=False),
        sa.Column("destination", sa.String(length=300), nullable=True),
        sa.PrimaryKeyConstraint("subscription_id", name=op.f("pk_dashboard_workflows")),
    )
    op.create_index(op.f("ix_dashboard_workflows_bot_id"), "dashboard_workflows", ["bot_id"], unique=False)


def downgrade() -> None:
    op.drop_index(op.f("ix_dashboard_workflows_bot_id"), table_name="dashboard_workflows")
    op.drop_table("dashboard_workflows")
