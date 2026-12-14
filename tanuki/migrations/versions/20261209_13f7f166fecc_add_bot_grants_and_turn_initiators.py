from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "13f7f166fecc"
down_revision: str | None = "40019ce18a0a"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "bot_grants",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("user_id", sa.Uuid(), nullable=False),
        sa.Column(
            "level",
            sa.Enum("USE", "EDIT", "OWNER", name="botaccesslevel", native_enum=False, length=16),
            nullable=False,
        ),
        sa.Column("granted_by", sa.Uuid(), nullable=True),
        sa.Column("created_at", sa.DateTime(timezone=True), server_default=sa.text("now()"), nullable=False),
        sa.Column("updated_at", sa.DateTime(timezone=True), server_default=sa.text("now()"), nullable=False),
        sa.ForeignKeyConstraint(
            ["bot_id"], ["bots.id"], name=op.f("fk_bot_grants_bot_id_bots"), ondelete="CASCADE"
        ),
        sa.ForeignKeyConstraint(
            ["granted_by"], ["users.id"], name=op.f("fk_bot_grants_granted_by_users"), ondelete="SET NULL"
        ),
        sa.ForeignKeyConstraint(
            ["user_id"], ["users.id"], name=op.f("fk_bot_grants_user_id_users"), ondelete="CASCADE"
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_bot_grants")),
        sa.UniqueConstraint("bot_id", "user_id", name=op.f("uq_bot_grants_bot_id")),
    )
    op.create_table(
        "slack_turn_messages",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("team_id", sa.String(length=32), nullable=False),
        sa.Column("channel_id", sa.String(length=32), nullable=False),
        sa.Column("ts", sa.String(length=32), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("initiator_user_id", sa.Uuid(), nullable=True),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_slack_turn_messages")),
        sa.UniqueConstraint("team_id", "channel_id", "ts", name=op.f("uq_slack_turn_messages_team_id")),
    )
    op.add_column("subscriptions", sa.Column("created_by_user_id", sa.Uuid(), nullable=True))
    op.create_foreign_key(
        op.f("fk_subscriptions_created_by_user_id_users"),
        "subscriptions",
        "users",
        ["created_by_user_id"],
        ["id"],
        ondelete="SET NULL",
    )


def downgrade() -> None:
    op.drop_constraint(op.f("fk_subscriptions_created_by_user_id_users"), "subscriptions", type_="foreignkey")
    op.drop_column("subscriptions", "created_by_user_id")
    op.drop_table("slack_turn_messages")
    op.drop_table("bot_grants")
