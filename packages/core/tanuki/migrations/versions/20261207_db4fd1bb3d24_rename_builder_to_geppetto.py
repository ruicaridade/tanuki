from collections.abc import Sequence

from alembic import op

revision: str = "db4fd1bb3d24"
down_revision: str | None = "516a9c4abc91"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.execute(
        "UPDATE bots SET name = 'geppetto' WHERE name = 'builder' AND builtin "
        "AND NOT EXISTS (SELECT 1 FROM bots WHERE name = 'geppetto')"
    )


def downgrade() -> None:
    op.execute(
        "UPDATE bots SET name = 'builder' WHERE name = 'geppetto' AND builtin "
        "AND NOT EXISTS (SELECT 1 FROM bots WHERE name = 'builder')"
    )
