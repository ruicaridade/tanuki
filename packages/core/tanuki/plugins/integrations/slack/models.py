from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy import DateTime, Enum, ForeignKey, String, Text, UniqueConstraint
from sqlalchemy.orm import Mapped, mapped_column, relationship

from tanuki.lib.clock import utc_now
from tanuki.models.base import TanukiBase
from tanuki.plugins.integrations.slack.schema import SlackAppStatus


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


class SlackTurnMessage(TanukiBase):
    __tablename__ = "slack_turn_messages"
    __table_args__ = (UniqueConstraint("team_id", "channel_id", "ts"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    team_id: Mapped[str] = mapped_column(String(32))
    channel_id: Mapped[str] = mapped_column(String(32))
    ts: Mapped[str] = mapped_column(String(32))
    bot_id: Mapped[UUID]
    initiator_user_id: Mapped[UUID | None]
    reply_to_request_id: Mapped[UUID | None]
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now)


class SlackApp(TanukiBase):
    __tablename__ = "slack_apps"
    __table_args__ = (UniqueConstraint("bot_id", "workspace_id"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    bot_id: Mapped[UUID]
    workspace_id: Mapped[UUID] = mapped_column(ForeignKey("slack_workspaces.id", ondelete="CASCADE"))
    status: Mapped[SlackAppStatus] = mapped_column(Enum(SlackAppStatus, native_enum=False, length=16))
    failure_reason: Mapped[str | None] = mapped_column(Text)
    app_id: Mapped[str | None] = mapped_column(String(32), unique=True)
    client_id: Mapped[str | None] = mapped_column(String(64))
    client_secret_sealed: Mapped[str | None] = mapped_column(Text)
    signing_secret_sealed: Mapped[str | None] = mapped_column(Text)
    manifest_digest: Mapped[str | None] = mapped_column(String(64))
    icon_digest: Mapped[str | None] = mapped_column(String(64))
    bot_token_sealed: Mapped[str | None] = mapped_column(Text)
    bot_user_id: Mapped[str | None] = mapped_column(String(32))
    installer_user_id: Mapped[str | None] = mapped_column(String(32))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now, onupdate=utc_now)

    workspace: Mapped[SlackWorkspace] = relationship(lazy="raise")
