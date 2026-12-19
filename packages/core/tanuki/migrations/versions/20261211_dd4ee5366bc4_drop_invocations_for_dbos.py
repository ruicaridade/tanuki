from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "dd4ee5366bc4"
down_revision: str | None = "6869b8645705"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.execute("UPDATE bots SET config = config - 'max_concurrency' WHERE config ? 'max_concurrency'")
    op.drop_index("ix_invocation_keys_key", table_name="invocation_keys")
    op.drop_table("invocation_keys")
    op.drop_index("ix_invocations_status_available_at", table_name="invocations")
    op.drop_table("invocations")


def downgrade() -> None:
    op.create_table(
        "invocations",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("event_id", sa.Uuid(), nullable=False),
        sa.Column("handler", sa.String(length=200), nullable=False),
        sa.Column("status", sa.String(length=16), nullable=False),
        sa.Column("attempts", sa.Integer(), nullable=False),
        sa.Column("max_attempts", sa.Integer(), nullable=False),
        sa.Column("available_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("lease_expires_at", sa.DateTime(timezone=True), nullable=True),
        sa.Column("failure_reason", sa.Text(), nullable=True),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("updated_at", sa.DateTime(timezone=True), nullable=False),
        sa.ForeignKeyConstraint(
            ["event_id"], ["events.id"], name=op.f("fk_invocations_event_id_events"), ondelete="CASCADE"
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_invocations")),
        sa.UniqueConstraint("event_id", "handler", name=op.f("uq_invocations_event_id")),
    )
    op.create_index(
        "ix_invocations_status_available_at", "invocations", ["status", "available_at"], unique=False
    )
    op.create_table(
        "invocation_keys",
        sa.Column("invocation_id", sa.Uuid(), nullable=False),
        sa.Column("key", sa.String(length=300), nullable=False),
        sa.Column("limit", sa.Integer(), nullable=False),
        sa.ForeignKeyConstraint(
            ["invocation_id"],
            ["invocations.id"],
            name=op.f("fk_invocation_keys_invocation_id_invocations"),
            ondelete="CASCADE",
        ),
        sa.PrimaryKeyConstraint("invocation_id", "key", name=op.f("pk_invocation_keys")),
    )
    op.create_index("ix_invocation_keys_key", "invocation_keys", ["key"], unique=False)
