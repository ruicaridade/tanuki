from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "da8303bf4594"
down_revision: str | None = "47b1da7cc361"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("deliveries", sa.Column("actor_id", sa.String(length=100), nullable=True))
    op.execute(
        "UPDATE deliveries SET actor_id = 'slack-' || (events.payload ->> 'team_id') || '-' "
        "|| coalesce(events.payload ->> 'user_id', 'unknown') "
        "FROM events WHERE events.id = deliveries.event_id"
    )
    op.alter_column("deliveries", "actor_id", nullable=False)


def downgrade() -> None:
    op.drop_column("deliveries", "actor_id")
