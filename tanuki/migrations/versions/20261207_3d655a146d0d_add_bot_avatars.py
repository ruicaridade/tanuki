from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision: str = "3d655a146d0d"
down_revision: str | None = "9d3c23b308c1"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("bots", sa.Column("avatar", postgresql.JSONB(astext_type=sa.Text()), nullable=True))
    op.execute(
        """UPDATE bots SET avatar = '{"shape": "round", "color": "sky", "face": "content", """
        """"glasses": null, "hat": null, "extra": null}'::jsonb"""
    )
    op.alter_column("bots", "avatar", nullable=False)


def downgrade() -> None:
    op.drop_column("bots", "avatar")
