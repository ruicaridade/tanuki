from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision: str = "396967a1a77c"
down_revision: str | None = "e3f1a656ef33"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "outcome_expectations",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("memory_actor_id", sa.String(), nullable=False),
        sa.Column("request_id", sa.Uuid(), nullable=False),
        sa.Column("subject", sa.String(), nullable=False),
        sa.Column("expectation", sa.String(), nullable=False),
        sa.Column("evaluate_after", sa.DateTime(timezone=True), nullable=True),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_outcome_expectations")),
    )
    op.create_index(
        op.f("ix_outcome_expectations_request_id"), "outcome_expectations", ["request_id"], unique=False
    )
    op.create_index(
        "ix_outcome_visibility",
        "outcome_expectations",
        ["bot_id", "memory_actor_id", "created_at"],
        unique=False,
    )
    op.create_table(
        "bot_controls",
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("paused", sa.Boolean(), nullable=False),
        sa.Column("hourly_usd", sa.Numeric(), nullable=True),
        sa.Column("daily_usd", sa.Numeric(), nullable=True),
        sa.Column("hourly_requests", sa.Integer(), nullable=True),
        sa.Column("daily_requests", sa.Integer(), nullable=True),
        sa.Column("approval_tools", postgresql.ARRAY(sa.Text()), nullable=False),
        sa.ForeignKeyConstraint(
            ["bot_id"], ["bots.id"], name=op.f("fk_bot_controls_bot_id_bots"), ondelete="CASCADE"
        ),
        sa.PrimaryKeyConstraint("bot_id", name=op.f("pk_bot_controls")),
    )
    op.create_table(
        "bot_request_charges",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("cost_usd", sa.Numeric(), nullable=True),
        sa.ForeignKeyConstraint(
            ["bot_id"], ["bots.id"], name=op.f("fk_bot_request_charges_bot_id_bots"), ondelete="CASCADE"
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_bot_request_charges")),
    )
    op.create_index(
        "ix_request_charges_bot_time", "bot_request_charges", ["bot_id", "created_at"], unique=False
    )
    op.create_table(
        "outcome_observations",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("outcome_id", sa.Uuid(), nullable=False),
        sa.Column("source", sa.String(), nullable=False),
        sa.Column("source_id", sa.Uuid(), nullable=False),
        sa.Column("result", sa.String(), nullable=False),
        sa.Column("observation", sa.String(), nullable=False),
        sa.Column("evidence", postgresql.ARRAY(sa.Text()), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
        sa.ForeignKeyConstraint(
            ["outcome_id"],
            ["outcome_expectations.id"],
            name=op.f("fk_outcome_observations_outcome_id_outcome_expectations"),
            ondelete="CASCADE",
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_outcome_observations")),
    )
    op.create_index(
        op.f("ix_outcome_observations_outcome_id"), "outcome_observations", ["outcome_id"], unique=False
    )
    op.create_table(
        "tool_approvals",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("bot_id", sa.Uuid(), nullable=False),
        sa.Column("request_id", sa.Uuid(), nullable=False),
        sa.Column("workflow_id", sa.String(), nullable=False),
        sa.Column("step", sa.String(), nullable=False),
        sa.Column("tool", sa.String(), nullable=False),
        sa.Column("arguments", sa.String(), nullable=False),
        sa.Column("expires_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("approved", sa.Boolean(), nullable=True),
        sa.Column("reviewer_id", sa.Uuid(), nullable=True),
        sa.ForeignKeyConstraint(
            ["bot_id"], ["bots.id"], name=op.f("fk_tool_approvals_bot_id_bots"), ondelete="CASCADE"
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_tool_approvals")),
    )
    op.create_index("ix_approval_request_step", "tool_approvals", ["request_id", "step"], unique=True)
    op.create_index(op.f("ix_tool_approvals_bot_id"), "tool_approvals", ["bot_id"], unique=False)


def downgrade() -> None:
    op.drop_index(op.f("ix_tool_approvals_bot_id"), table_name="tool_approvals")
    op.drop_index("ix_approval_request_step", table_name="tool_approvals")
    op.drop_table("tool_approvals")
    op.drop_index(op.f("ix_outcome_observations_outcome_id"), table_name="outcome_observations")
    op.drop_table("outcome_observations")
    op.drop_index("ix_request_charges_bot_time", table_name="bot_request_charges")
    op.drop_table("bot_request_charges")
    op.drop_table("bot_controls")
    op.drop_index("ix_outcome_visibility", table_name="outcome_expectations")
    op.drop_index(op.f("ix_outcome_expectations_request_id"), table_name="outcome_expectations")
    op.drop_table("outcome_expectations")
