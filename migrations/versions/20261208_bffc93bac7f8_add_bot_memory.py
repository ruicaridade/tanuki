from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "bffc93bac7f8"
down_revision: str | None = "a83b42251f0d"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("bots", sa.Column("memory_id", sa.String(length=100), nullable=True))
    op.add_column("bots", sa.Column("memory_arn", sa.String(length=200), nullable=True))


def downgrade() -> None:
    op.drop_column("bots", "memory_arn")
    op.drop_column("bots", "memory_id")
