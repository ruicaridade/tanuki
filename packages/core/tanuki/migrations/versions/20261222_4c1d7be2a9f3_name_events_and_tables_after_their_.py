from collections.abc import Mapping, Sequence
from typing import Any

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

revision: str = "4c1d7be2a9f3"
down_revision: str | None = "8349ad0de815"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

EVENT_TYPES = {
    "dashboard.workflow.saved": "workflows.workflow.saved",
    "dashboard.draft.deleted": "workflows.draft.deleted",
    "dashboard.step.requested": "workflows.step.requested",
    "dashboard.step.blocked": "workflows.step.blocked",
    "dashboard.step.completed": "workflows.step.completed",
    "dashboard.action.requested": "workflows.action.requested",
    "dashboard.notification.delivered": "workflows.notification.delivered",
    "dashboard.thread.created": "chat.thread.created",
    "dashboard.thread.updated": "chat.thread.updated",
    "dashboard.thread_status.changed": "chat.thread_status.changed",
}
TABLES = {"dashboard_workflows": "workflow_definitions", "dashboard_threads": "chat_threads"}
CONSTRAINTS = {
    "workflow_definitions": {"pk_dashboard_workflows": "pk_workflow_definitions"},
    "chat_threads": {"pk_dashboard_threads": "pk_chat_threads"},
}
INDEXES = {
    "ix_dashboard_workflows_bot_id": "ix_workflow_definitions_bot_id",
    "ix_dashboard_threads_bot_id": "ix_chat_threads_bot_id",
    "ix_dashboard_threads_inbox": "ix_chat_threads_inbox",
    "ix_dashboard_threads_active_time": "ix_chat_threads_active_time",
}
KEYED = ("events", "event_keys")
TYPED = {"events": "type", "subscriptions": "event_type"}
DOCUMENTS = (("events", "payload"), ("workflow_definitions", "graph"), ("workflow_definitions", "draft"))


def rename_events(names: Mapping[str, str]) -> None:
    connection = op.get_bind()

    for table, column in TYPED.items():
        typed = sa.table(table, sa.column(column))
        for old, new in names.items():
            connection.execute(sa.update(typed).where(typed.c[column] == old).values({column: new}))

    for table in KEYED:
        keyed = sa.table(table, sa.column("key", sa.String()))
        for old, new in names.items():
            connection.execute(
                sa.update(keyed)
                .where(keyed.c.key.startswith(f"{old}:", autoescape=True))
                .values(key=sa.func.concat(new, sa.func.substr(keyed.c.key, len(old) + 1)))
            )

    for table, column in DOCUMENTS:
        document = sa.table(table, sa.column(column))
        original = sa.cast(document.c[column], sa.Text())
        renamed: sa.ColumnElement[Any] = original
        for old, new in names.items():
            renamed = sa.func.replace(renamed, f'"{old}', f'"{new}')
        connection.execute(
            sa.update(document)
            .where(sa.or_(*(original.contains(f'"{old}', autoescape=True) for old in names)))
            .values({column: sa.cast(renamed, postgresql.JSONB())})
        )


def upgrade() -> None:
    for old, new in TABLES.items():
        op.rename_table(old, new)

    for table, names in CONSTRAINTS.items():
        for old, new in names.items():
            op.execute(sa.DDL(f"ALTER TABLE {table} RENAME CONSTRAINT {old} TO {new}"))

    for old, new in INDEXES.items():
        op.execute(sa.DDL(f"ALTER INDEX {old} RENAME TO {new}"))

    rename_events(names=EVENT_TYPES)
    op.drop_column("bot_request_charges", "reserved_usd")


def downgrade() -> None:
    op.add_column(
        "bot_request_charges",
        sa.Column("reserved_usd", sa.Numeric(), server_default="0.10", nullable=False),
    )
    rename_events(names={new: old for old, new in EVENT_TYPES.items()})

    for old, new in INDEXES.items():
        op.execute(sa.DDL(f"ALTER INDEX {new} RENAME TO {old}"))

    for table, names in CONSTRAINTS.items():
        for old, new in names.items():
            op.execute(sa.DDL(f"ALTER TABLE {table} RENAME CONSTRAINT {new} TO {old}"))

    for old, new in TABLES.items():
        op.rename_table(new, old)
