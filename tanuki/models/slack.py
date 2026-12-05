from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy import DateTime, Enum, ForeignKey, String, Text, UniqueConstraint
from sqlalchemy.orm import Mapped, mapped_column, relationship

from tanuki.lib.clock import utc_now
from tanuki.models.base import TanukiBase
from tanuki.models.bot import Bot
from tanuki.schema.slack import SlackAppStatus


class SlackWorkspace(TanukiBase):
    __tablename__ = "slack_workspaces"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    team_id: Mapped[str] = mapped_column(String(32), unique=True)
    user_id: Mapped[str] = mapped_column(String(32))
    refresh_token_sealed: Mapped[str] = mapped_column(Text)
    access_token_sealed: Mapped[str] = mapped_column(Text)
    access_expires_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now, onupdate=utc_now)


class SlackApp(TanukiBase):
    __tablename__ = "slack_apps"
    __table_args__ = (UniqueConstraint("bot_id", "workspace_id"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"))
    workspace_id: Mapped[UUID] = mapped_column(ForeignKey("slack_workspaces.id", ondelete="CASCADE"))
    status: Mapped[SlackAppStatus] = mapped_column(Enum(SlackAppStatus, native_enum=False, length=16))
    failure_reason: Mapped[str | None] = mapped_column(Text)
    app_id: Mapped[str | None] = mapped_column(String(32), unique=True)
    client_id: Mapped[str | None] = mapped_column(String(64))
    client_secret_sealed: Mapped[str | None] = mapped_column(Text)
    signing_secret_sealed: Mapped[str | None] = mapped_column(Text)
    manifest_digest: Mapped[str | None] = mapped_column(String(64))
    bot_token_sealed: Mapped[str | None] = mapped_column(Text)
    bot_user_id: Mapped[str | None] = mapped_column(String(32))
    installer_user_id: Mapped[str | None] = mapped_column(String(32))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now, onupdate=utc_now)

    bot: Mapped[Bot] = relationship(lazy="raise")
    workspace: Mapped[SlackWorkspace] = relationship(lazy="raise")
