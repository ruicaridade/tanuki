from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision: str = "e78c2a3a0a15"
down_revision: str | None = "f40a93bc0e4f"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "workflow_revisions",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("workflow_id", sa.Uuid(), nullable=False),
        sa.Column("family_id", sa.Uuid(), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("user_id", sa.Uuid(), nullable=False),
        sa.Column("visibility", sa.String(), nullable=True),
        sa.Column("requests", postgresql.ARRAY(sa.String()), nullable=False),
        sa.Column("plan", sa.String(), nullable=False),
        sa.Column("delegated", sa.Boolean(), nullable=False),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_workflow_revisions")),
    )
    op.create_index(op.f("ix_workflow_revisions_bot_id"), "workflow_revisions", ["bot_id"], unique=False)
    op.create_index(
        op.f("ix_workflow_revisions_family_id"), "workflow_revisions", ["family_id"], unique=False
    )
    op.create_index(
        op.f("ix_workflow_revisions_workflow_id"), "workflow_revisions", ["workflow_id"], unique=False
    )
    op.add_column(
        "bot_request_charges", sa.Column("reserved_usd", sa.Numeric(), server_default="0.10", nullable=False)
    )


def downgrade() -> None:
    op.drop_column("bot_request_charges", "reserved_usd")
    op.drop_index(op.f("ix_workflow_revisions_workflow_id"), table_name="workflow_revisions")
    op.drop_index(op.f("ix_workflow_revisions_family_id"), table_name="workflow_revisions")
    op.drop_index(op.f("ix_workflow_revisions_bot_id"), table_name="workflow_revisions")
    op.drop_table("workflow_revisions")
