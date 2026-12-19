from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "e3f1a656ef33"
down_revision: str | None = "ad14533cefa8"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "memory_reactions",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("message_id", sa.Uuid(), nullable=False),
        sa.Column("actor_id", sa.String(), nullable=False),
        sa.Column("emoji", sa.String(), nullable=False),
        sa.Column("added", sa.Boolean(), nullable=False),
        sa.Column("occurred_at", sa.DateTime(timezone=True), nullable=False),
        sa.ForeignKeyConstraint(
            ["message_id"],
            ["memory_messages.id"],
            name=op.f("fk_memory_reactions_message_id_memory_messages"),
            ondelete="CASCADE",
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_memory_reactions")),
    )
    op.create_index(
        "ix_memory_reactions_emoji_message", "memory_reactions", ["emoji", "message_id"], unique=False
    )
    op.create_index(op.f("ix_memory_reactions_message_id"), "memory_reactions", ["message_id"], unique=False)
    op.add_column("memory_messages", sa.Column("reply_to_request_id", sa.Uuid(), nullable=True))
    op.create_unique_constraint(
        op.f("uq_memory_messages_reply_to_request_id"), "memory_messages", ["reply_to_request_id"]
    )
    op.add_column("slack_turn_messages", sa.Column("reply_to_request_id", sa.Uuid(), nullable=True))


def downgrade() -> None:
    op.drop_column("slack_turn_messages", "reply_to_request_id")
    op.drop_constraint(op.f("uq_memory_messages_reply_to_request_id"), "memory_messages", type_="unique")
    op.drop_column("memory_messages", "reply_to_request_id")
    op.drop_index(op.f("ix_memory_reactions_message_id"), table_name="memory_reactions")
    op.drop_index("ix_memory_reactions_emoji_message", table_name="memory_reactions")
    op.drop_table("memory_reactions")
