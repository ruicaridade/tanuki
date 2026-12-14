from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision: str = "3b559c65b659"
down_revision: str | None = "da8303bf4594"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.drop_index(op.f("ix_instructions_bot_id_created_at"), table_name="instructions")
    op.drop_table("instructions")
    op.drop_column("bots", "dreamed_at")
    op.drop_column("bots", "instructions")


def downgrade() -> None:
    op.add_column("bots", sa.Column("instructions", sa.TEXT(), autoincrement=False, nullable=True))
    op.add_column(
        "bots",
        sa.Column("dreamed_at", postgresql.TIMESTAMP(timezone=True), autoincrement=False, nullable=True),
    )
    op.create_table(
        "instructions",
        sa.Column("id", sa.UUID(), autoincrement=False, nullable=False),
        sa.Column("bot_id", sa.UUID(), autoincrement=False, nullable=False),
        sa.Column("summary", sa.TEXT(), autoincrement=False, nullable=False),
        sa.Column("urgency", sa.VARCHAR(length=16), autoincrement=False, nullable=False),
        sa.Column("session_id", sa.VARCHAR(length=100), autoincrement=False, nullable=False),
        sa.Column("created_at", postgresql.TIMESTAMP(timezone=True), autoincrement=False, nullable=False),
        sa.Column("revoked_at", postgresql.TIMESTAMP(timezone=True), autoincrement=False, nullable=True),
        sa.ForeignKeyConstraint(
            ["bot_id"], ["bots.id"], name=op.f("fk_instructions_bot_id_bots"), ondelete="CASCADE"
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_instructions")),
    )
    op.create_index(
        op.f("ix_instructions_bot_id_created_at"), "instructions", ["bot_id", "created_at"], unique=False
    )
