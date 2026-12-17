from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "f40a93bc0e4f"
down_revision: str | None = "d7897b52c101"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "workflow_recovery",
        sa.Column("workflow_id", sa.Uuid(), nullable=False),
        sa.Column("event_id", sa.Uuid(), nullable=False),
        sa.PrimaryKeyConstraint("workflow_id", name=op.f("pk_workflow_recovery")),
    )


def downgrade() -> None:
    op.drop_table("workflow_recovery")
