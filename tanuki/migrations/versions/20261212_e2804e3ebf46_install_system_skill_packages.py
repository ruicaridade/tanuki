from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

revision: str = "e2804e3ebf46"
down_revision: str | None = "9e4a263d6b73"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "skill_packages",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("repository", sa.String(length=140), nullable=False),
        sa.Column("directory", sa.String(length=255), nullable=False),
        sa.Column("releases_only", sa.Boolean(), nullable=False),
        sa.Column("checked_revision", sa.String(length=64), nullable=True),
        sa.Column("credential", sa.Text(), nullable=True),
        sa.Column("name", sa.String(length=128), nullable=True),
        sa.Column("version", sa.String(length=128), nullable=True),
        sa.Column("revision", sa.String(length=64), nullable=True),
        sa.Column("request_id", sa.Uuid(), nullable=True),
        sa.Column("checked_at", sa.DateTime(timezone=True), nullable=True),
        sa.Column("error", sa.Text(), nullable=True),
        sa.Column("skipped", sa.Integer(), nullable=False),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_skill_packages")),
        sa.UniqueConstraint("repository", "directory", name=op.f("uq_skill_packages_repository")),
    )
    op.create_table(
        "package_skills",
        sa.Column("id", sa.Uuid(), nullable=False),
        sa.Column("package_id", sa.Uuid(), nullable=False),
        sa.Column("name", sa.String(length=64), nullable=False),
        sa.Column("description", sa.Text(), nullable=False),
        sa.Column("enabled", sa.Boolean(), nullable=False),
        sa.ForeignKeyConstraint(
            ["package_id"],
            ["skill_packages.id"],
            name=op.f("fk_package_skills_package_id_skill_packages"),
            ondelete="CASCADE",
        ),
        sa.PrimaryKeyConstraint("id", name=op.f("pk_package_skills")),
        sa.UniqueConstraint("package_id", "name", name=op.f("uq_package_skills_package_id")),
    )
    op.create_index(
        "ix_enabled_skill_name", "package_skills", ["name"], unique=True, postgresql_where=sa.text("enabled")
    )
    op.create_table(
        "package_skill_files",
        sa.Column("skill_id", sa.Uuid(), nullable=False),
        sa.Column("path", sa.String(length=255), nullable=False),
        sa.Column("content", sa.LargeBinary(), nullable=False),
        sa.ForeignKeyConstraint(
            ["skill_id"],
            ["package_skills.id"],
            name=op.f("fk_package_skill_files_skill_id_package_skills"),
            ondelete="CASCADE",
        ),
        sa.PrimaryKeyConstraint("skill_id", "path", name=op.f("pk_package_skill_files")),
    )


def downgrade() -> None:
    op.drop_table("package_skill_files")
    op.drop_index("ix_enabled_skill_name", table_name="package_skills", postgresql_where=sa.text("enabled"))
    op.drop_table("package_skills")
    op.drop_table("skill_packages")
