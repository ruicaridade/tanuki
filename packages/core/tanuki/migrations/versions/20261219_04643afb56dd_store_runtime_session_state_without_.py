from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision: str = "04643afb56dd"
down_revision: str | None = "d622d08e4499"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.alter_column(
        "bot_sessions", "context", existing_type=postgresql.JSONB(), nullable=True, server_default=None
    )
    op.execute(
        "UPDATE bot_sessions SET context = CASE WHEN context = '[]'::jsonb THEN NULL "
        "ELSE jsonb_build_object('harness', 'pydantic_ai', 'payload', context) END "
        "WHERE jsonb_typeof(context) = 'array'"
    )
    op.drop_column("bot_sessions", "workspace_id")


def downgrade() -> None:
    op.add_column("bot_sessions", sa.Column("workspace_id", sa.String(length=100), nullable=True))
    op.execute("UPDATE bot_sessions SET context = '[]'::jsonb WHERE context IS NULL")
    op.alter_column(
        "bot_sessions",
        "context",
        existing_type=postgresql.JSONB(),
        nullable=False,
        server_default=sa.text("'[]'::jsonb"),
    )
