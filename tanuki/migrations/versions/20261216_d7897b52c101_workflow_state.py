from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "d7897b52c101"
down_revision: str | None = "396967a1a77c"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "workflow_state",
        sa.Column("workflow_id", sa.Uuid(), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("name", sa.String(length=100), nullable=False),
        sa.Column("value", sa.String(), nullable=False),
        sa.Column("revision", sa.Integer(), nullable=False),
        sa.PrimaryKeyConstraint("workflow_id", "bot_id", "name", name=op.f("pk_workflow_state")),
    )


def downgrade() -> None:
    op.drop_table("workflow_state")
