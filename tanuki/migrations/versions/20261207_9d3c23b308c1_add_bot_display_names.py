from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "9d3c23b308c1"
down_revision: str | None = "db4fd1bb3d24"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("bots", sa.Column("display_name", sa.String(length=35), nullable=True))
    op.execute("UPDATE bots SET display_name = initcap(replace(name, '_', ' '))")
    op.alter_column("bots", "display_name", nullable=False)


def downgrade() -> None:
    op.drop_column("bots", "display_name")
