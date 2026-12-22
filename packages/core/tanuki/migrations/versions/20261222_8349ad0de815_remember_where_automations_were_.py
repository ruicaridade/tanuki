from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision: str = "8349ad0de815"
down_revision: str | None = "b9ae2a61ea2a"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("subscriptions", sa.Column("home", postgresql.JSONB(), nullable=True))


def downgrade() -> None:
    op.drop_column("subscriptions", "home")
