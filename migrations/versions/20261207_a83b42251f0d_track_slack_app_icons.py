from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "a83b42251f0d"
down_revision: str | None = "30f43dd7597e"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("slack_apps", sa.Column("icon_digest", sa.String(length=64), nullable=True))


def downgrade() -> None:
    op.drop_column("slack_apps", "icon_digest")
