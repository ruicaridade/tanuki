from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "35d3ecb92d74"
down_revision: str | None = "13f7f166fecc"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "aws_bot_roles",
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("role_arn", sa.String(length=2048), nullable=False),
        sa.Column("assigned_by", sa.Uuid(), nullable=True),
        sa.Column("created_at", sa.DateTime(timezone=True), server_default=sa.text("now()"), nullable=False),
        sa.Column("updated_at", sa.DateTime(timezone=True), server_default=sa.text("now()"), nullable=False),
        sa.PrimaryKeyConstraint("bot_id", name=op.f("pk_aws_bot_roles")),
    )


def downgrade() -> None:
    op.drop_table("aws_bot_roles")
