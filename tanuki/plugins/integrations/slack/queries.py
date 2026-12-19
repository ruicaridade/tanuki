from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import Select, exists, select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import joinedload

from tanuki.plugins.integrations.slack.models import SlackApp, SlackTurnMessage, SlackWorkspace
from tanuki.plugins.integrations.slack.schema import USABLE_APP_STATUSES, SlackAppStatus

APP_RELATIONS = (joinedload(SlackApp.workspace),)


async def get_slack_workspace(db: AsyncSession, team_id: str) -> SlackWorkspace:
    result = await db.execute(select(SlackWorkspace).where(SlackWorkspace.team_id == team_id))
    return result.scalar_one()


async def get_slack_workspace_for_update(db: AsyncSession, workspace_id: UUID) -> SlackWorkspace:
    result = await db.execute(
        select(SlackWorkspace)
        .where(SlackWorkspace.id == workspace_id)
        .with_for_update()
        .execution_options(populate_existing=True),
    )
    return result.scalar_one()


async def exists_slack_workspace(db: AsyncSession, team_id: str) -> bool:
    result = await db.execute(select(exists().where(SlackWorkspace.team_id == team_id)))
    return result.scalar_one()


async def list_slack_workspaces(db: AsyncSession) -> Sequence[SlackWorkspace]:
    result = await db.execute(select(SlackWorkspace).order_by(SlackWorkspace.created_at))
    return result.scalars().all()


async def create_slack_workspace(
    db: AsyncSession,
    *,
    team_id: str,
    user_id: str,
    refresh_token_sealed: str,
    access_token_sealed: str,
    access_expires_at: datetime,
) -> SlackWorkspace:
    workspace = SlackWorkspace(
        team_id=team_id,
        user_id=user_id,
        refresh_token_sealed=refresh_token_sealed,
        access_token_sealed=access_token_sealed,
        access_expires_at=access_expires_at,
    )
    db.add(workspace)
    await db.flush()
    return workspace


async def update_slack_workspace_tokens(
    db: AsyncSession,
    workspace: SlackWorkspace,
    *,
    user_id: str,
    refresh_token_sealed: str,
    access_token_sealed: str,
    access_expires_at: datetime,
) -> SlackWorkspace:
    workspace.user_id = user_id
    workspace.refresh_token_sealed = refresh_token_sealed
    workspace.access_token_sealed = access_token_sealed
    workspace.access_expires_at = access_expires_at
    await db.flush()
    return workspace


async def delete_slack_workspace(db: AsyncSession, workspace: SlackWorkspace) -> None:
    await db.delete(workspace)
    await db.flush()


async def get_slack_app(db: AsyncSession, slack_app_id: UUID) -> SlackApp:
    result = await db.execute(select(SlackApp).options(*APP_RELATIONS).where(SlackApp.id == slack_app_id))
    return result.scalar_one()


async def exists_slack_app(db: AsyncSession, slack_app_id: UUID) -> bool:
    result = await db.execute(select(exists().where(SlackApp.id == slack_app_id)))
    return result.scalar_one()


async def get_slack_app_for_app_id(db: AsyncSession, app_id: str) -> SlackApp:
    result = await db.execute(select(SlackApp).options(*APP_RELATIONS).where(SlackApp.app_id == app_id))
    return result.scalar_one()


async def exists_slack_app_for_app_id(db: AsyncSession, app_id: str) -> bool:
    result = await db.execute(select(exists().where(SlackApp.app_id == app_id)))
    return result.scalar_one()


async def get_slack_app_for_bot_user(db: AsyncSession, team_id: str, bot_user_id: str) -> SlackApp:
    result = await db.execute(
        select(SlackApp)
        .options(*APP_RELATIONS)
        .join(SlackApp.workspace)
        .where(SlackWorkspace.team_id == team_id, SlackApp.bot_user_id == bot_user_id),
    )
    return result.scalar_one()


async def exists_slack_app_for_bot_user(db: AsyncSession, team_id: str, bot_user_id: str) -> bool:
    result = await db.execute(
        select(
            exists()
            .where(SlackApp.workspace_id == SlackWorkspace.id)
            .where(SlackWorkspace.team_id == team_id, SlackApp.bot_user_id == bot_user_id),
        ),
    )
    return result.scalar_one()


async def get_bot_slack_app(db: AsyncSession, bot_id: UUID, team_id: str) -> SlackApp:
    result = await db.execute(
        select(SlackApp)
        .options(*APP_RELATIONS)
        .join(SlackApp.workspace)
        .where(SlackApp.bot_id == bot_id, SlackWorkspace.team_id == team_id),
    )
    return result.scalar_one()


async def exists_bot_slack_app(db: AsyncSession, bot_id: UUID, team_id: str) -> bool:
    result = await db.execute(
        select(
            exists()
            .where(SlackApp.workspace_id == SlackWorkspace.id)
            .where(SlackApp.bot_id == bot_id, SlackWorkspace.team_id == team_id),
        ),
    )
    return result.scalar_one()


async def list_bot_slack_apps(db: AsyncSession, bot_id: UUID) -> Sequence[SlackApp]:
    result = await db.execute(
        select(SlackApp)
        .options(*APP_RELATIONS)
        .where(SlackApp.bot_id == bot_id)
        .order_by(SlackApp.created_at),
    )
    return result.scalars().all()


async def list_workspace_slack_apps(db: AsyncSession, workspace: SlackWorkspace) -> Sequence[SlackApp]:
    result = await db.execute(
        select(SlackApp)
        .options(*APP_RELATIONS)
        .where(SlackApp.workspace_id == workspace.id)
        .order_by(SlackApp.created_at),
    )
    return result.scalars().all()


async def list_slack_apps(db: AsyncSession) -> Sequence[SlackApp]:
    result = await db.execute(select(SlackApp).options(*APP_RELATIONS).order_by(SlackApp.created_at))
    return result.scalars().all()


async def list_slack_app_signing_secrets(db: AsyncSession) -> Sequence[str]:
    result = await db.execute(
        select(SlackApp.signing_secret_sealed).where(SlackApp.signing_secret_sealed.is_not(None))
    )
    return [sealed for sealed in result.scalars().all() if sealed is not None]


async def exists_slack_app_awaiting_secret(db: AsyncSession) -> bool:
    result = await db.execute(
        select(
            exists().where(
                SlackApp.signing_secret_sealed.is_(None), SlackApp.status == SlackAppStatus.PENDING
            ),
        ),
    )
    return result.scalar_one()


async def create_slack_app(db: AsyncSession, *, bot_id: UUID, workspace: SlackWorkspace) -> SlackApp:
    slack_app = SlackApp(bot_id=bot_id, workspace=workspace, status=SlackAppStatus.PENDING)
    db.add(slack_app)
    await db.flush()
    return slack_app


async def update_slack_app_creation(
    db: AsyncSession,
    slack_app: SlackApp,
    *,
    app_id: str,
    client_id: str,
    client_secret_sealed: str,
    signing_secret_sealed: str,
    manifest_digest: str,
) -> SlackApp:
    slack_app.status = SlackAppStatus.CREATED
    slack_app.failure_reason = None
    slack_app.app_id = app_id
    slack_app.client_id = client_id
    slack_app.client_secret_sealed = client_secret_sealed
    slack_app.signing_secret_sealed = signing_secret_sealed
    slack_app.manifest_digest = manifest_digest
    await db.flush()
    return slack_app


async def update_slack_app_pending(db: AsyncSession, slack_app: SlackApp) -> SlackApp:
    slack_app.status = SlackAppStatus.PENDING
    slack_app.failure_reason = None
    await db.flush()
    return slack_app


async def update_slack_app_failure(db: AsyncSession, slack_app: SlackApp, *, failure_reason: str) -> SlackApp:
    slack_app.status = SlackAppStatus.FAILED
    slack_app.failure_reason = failure_reason
    await db.flush()
    return slack_app


async def update_slack_app_manifest(
    db: AsyncSession,
    slack_app: SlackApp,
    *,
    manifest_digest: str,
    status: SlackAppStatus,
) -> SlackApp:
    slack_app.manifest_digest = manifest_digest
    slack_app.status = status
    await db.flush()
    return slack_app


async def update_slack_app_icon(db: AsyncSession, slack_app: SlackApp, *, icon_digest: str) -> SlackApp:
    slack_app.icon_digest = icon_digest
    await db.flush()
    return slack_app


async def update_slack_app_installation(
    db: AsyncSession,
    slack_app: SlackApp,
    *,
    bot_token_sealed: str,
    bot_user_id: str,
) -> SlackApp:
    slack_app.status = SlackAppStatus.INSTALLED
    slack_app.bot_token_sealed = bot_token_sealed
    slack_app.bot_user_id = bot_user_id
    await db.flush()
    return slack_app


async def update_slack_app_uninstalled(db: AsyncSession, slack_app: SlackApp) -> SlackApp:
    slack_app.status = SlackAppStatus.CREATED
    slack_app.bot_token_sealed = None
    await db.flush()
    return slack_app


async def delete_slack_app(db: AsyncSession, slack_app: SlackApp) -> None:
    await db.delete(slack_app)
    await db.flush()


def _installed_in_team(team_id: str) -> Select[SlackApp]:
    return (
        select(SlackApp)
        .join(SlackWorkspace, SlackApp.workspace_id == SlackWorkspace.id)
        .where(
            SlackWorkspace.team_id == team_id,
            SlackApp.status.in_(USABLE_APP_STATUSES),
            SlackApp.bot_token_sealed.is_not(None),
        )
        .order_by(SlackApp.created_at)
    )


async def exists_installed_slack_app(db: AsyncSession, team_id: str) -> bool:
    result = await db.execute(select(_installed_in_team(team_id=team_id).exists()))
    return result.scalar_one()


async def get_installed_slack_app(db: AsyncSession, team_id: str) -> SlackApp:
    result = await db.execute(_installed_in_team(team_id=team_id).limit(1))
    return result.scalars().one()


async def exists_slack_turn_message(db: AsyncSession, team_id: str, channel_id: str, ts: str) -> bool:
    result = await db.execute(
        select(
            exists().where(
                SlackTurnMessage.team_id == team_id,
                SlackTurnMessage.channel_id == channel_id,
                SlackTurnMessage.ts == ts,
            ),
        ),
    )
    return result.scalar_one()


async def get_slack_turn_message(
    db: AsyncSession, team_id: str, channel_id: str, ts: str
) -> SlackTurnMessage:
    result = await db.execute(
        select(SlackTurnMessage).where(
            SlackTurnMessage.team_id == team_id,
            SlackTurnMessage.channel_id == channel_id,
            SlackTurnMessage.ts == ts,
        ),
    )
    return result.scalar_one()


async def find_reply_target(
    db: AsyncSession, *, app_id: str, team_id: str, channel_id: str, ts: str, user_id: str
) -> tuple[UUID, UUID] | None:
    result = await db.execute(
        select(SlackTurnMessage.bot_id, SlackTurnMessage.reply_to_request_id)
        .join(SlackApp, SlackApp.bot_id == SlackTurnMessage.bot_id)
        .join(SlackWorkspace, SlackWorkspace.id == SlackApp.workspace_id)
        .where(
            SlackApp.app_id == app_id,
            SlackApp.bot_user_id != user_id,
            SlackApp.status.in_(USABLE_APP_STATUSES),
            SlackWorkspace.team_id == team_id,
            SlackTurnMessage.team_id == team_id,
            SlackTurnMessage.channel_id == channel_id,
            SlackTurnMessage.ts == ts,
            SlackTurnMessage.reply_to_request_id.is_not(None),
        )
    )
    row = result.one_or_none()
    return None if row is None or row[1] is None else (row[0], row[1])


async def create_slack_turn_message(
    db: AsyncSession,
    *,
    team_id: str,
    channel_id: str,
    ts: str,
    bot_id: UUID,
    initiator_user_id: UUID | None,
    reply_to_request_id: UUID | None,
) -> None:
    statement = (
        insert(SlackTurnMessage)
        .values(
            team_id=team_id,
            channel_id=channel_id,
            ts=ts,
            bot_id=bot_id,
            initiator_user_id=initiator_user_id,
            reply_to_request_id=reply_to_request_id,
        )
        .on_conflict_do_nothing(
            index_elements=[SlackTurnMessage.team_id, SlackTurnMessage.channel_id, SlackTurnMessage.ts]
        )
    )
    await db.execute(statement)
    await db.flush()
