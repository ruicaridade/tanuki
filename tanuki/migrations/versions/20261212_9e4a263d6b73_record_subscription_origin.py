from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "9e4a263d6b73"
down_revision: str | None = "8048cb448b18"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column(
        "subscriptions",
        sa.Column(
            "origin",
            sa.Enum("USER", "BOT", "SYSTEM", name="subscriptionorigin", native_enum=False, length=16),
            server_default="USER",
            nullable=False,
        ),
    )

    op.execute("""
        UPDATE subscriptions
        SET origin = 'SYSTEM'
        WHERE created_by = 'slack' AND event_type = 'slack.message.received'
    """)
    op.execute("""
        UPDATE subscriptions AS subscription
        SET origin = 'BOT'
        WHERE origin = 'USER' AND (
            created_by LIKE 'slack-%'
            OR starts_with(created_by, 'google_drive:')
            OR created_by LIKE 'schedules:%'
            OR subscription.id::text IN (
                SELECT creation.payload ->> 'subscription_id'
                FROM events AS creation
                JOIN events AS cause ON cause.id = creation.causation_id
                WHERE creation.type = 'bot.subscription.created'
                  AND cause.type = 'bot.turn.requested'
            )
        )
    """)


def downgrade() -> None:
    op.drop_column("subscriptions", "origin")
