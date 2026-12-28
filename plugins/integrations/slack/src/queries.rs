use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{PgExecutor, query, query_as, query_scalar};
use tanuki_plugin::protocol::PluginEvent;
use uuid::Uuid;

use crate::errors::Result;
use crate::models::{App, AppCredentials, KnownMember, ReplyTarget, TurnMessage, Workspace, WorkspaceTokens};
use crate::schema::SlackAppStatus;

macro_rules! query_apps {
    ($rest:literal $(, $value:expr)* $(,)?) => {
        query_as!(
            App,
            r#"SELECT app.id, app.bot_id, app.workspace_id, workspace.team_id, app.status AS "status: _",
                app.failure_reason, app.app_id, app.client_id, app.client_secret_sealed,
                app.signing_secret_sealed, app.manifest_digest, app.icon_digest, app.bot_token_sealed,
                app.bot_user_id, app.install_id, app.updated_at
            FROM slack_apps AS app
            JOIN slack_workspaces AS workspace ON workspace.id = app.workspace_id "# + $rest
            $(, $value)*
        )
    };
}

pub async fn find_workspace(db: impl PgExecutor<'_>, team_id: &str) -> Result<Option<Workspace>> {
    let query = query_as!(Workspace, "SELECT * FROM slack_workspaces WHERE team_id = $1", team_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn get_workspace(db: impl PgExecutor<'_>, workspace_id: Uuid) -> Result<Workspace> {
    let query = query_as!(Workspace, "SELECT * FROM slack_workspaces WHERE id = $1", workspace_id);
    Ok(query.fetch_one(db).await?)
}

pub async fn get_workspace_for_update(db: impl PgExecutor<'_>, workspace_id: Uuid) -> Result<Workspace> {
    let query = query_as!(Workspace, "SELECT * FROM slack_workspaces WHERE id = $1 FOR UPDATE", workspace_id);
    Ok(query.fetch_one(db).await?)
}

pub async fn find_removing_workspace(
    db: impl PgExecutor<'_>,
    workspace_id: Uuid,
) -> Result<Option<Workspace>> {
    let query = query_as!(
        Workspace,
        "SELECT * FROM slack_workspaces WHERE id = $1 AND removing FOR UPDATE",
        workspace_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_workspaces(db: impl PgExecutor<'_>) -> Result<Vec<Workspace>> {
    let query = query_as!(Workspace, "SELECT * FROM slack_workspaces ORDER BY created_at");
    Ok(query.fetch_all(db).await?)
}

pub async fn create_workspace(db: impl PgExecutor<'_>, tokens: &WorkspaceTokens) -> Result<Workspace> {
    let query = query_as!(
        Workspace,
        "INSERT INTO slack_workspaces
            (id, team_id, user_id, refresh_token_sealed, access_token_sealed, access_expires_at,
            created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, now(), now())
        RETURNING *",
        Uuid::now_v7(),
        tokens.team_id,
        tokens.user_id,
        tokens.refresh_token_sealed,
        tokens.access_token_sealed,
        tokens.access_expires_at
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_workspace_tokens(
    db: impl PgExecutor<'_>,
    workspace_id: Uuid,
    tokens: &WorkspaceTokens,
) -> Result<Workspace> {
    let query = query_as!(
        Workspace,
        "UPDATE slack_workspaces
        SET user_id = $2, refresh_token_sealed = $3, access_token_sealed = $4, access_expires_at = $5,
            updated_at = now()
        WHERE id = $1
        RETURNING *",
        workspace_id,
        tokens.user_id,
        tokens.refresh_token_sealed,
        tokens.access_token_sealed,
        tokens.access_expires_at
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_workspace_removing(db: impl PgExecutor<'_>, workspace_id: Uuid) -> Result {
    let query =
        query!("UPDATE slack_workspaces SET removing = true, updated_at = now() WHERE id = $1", workspace_id);
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_workspace(db: impl PgExecutor<'_>, workspace_id: Uuid) -> Result {
    query!("DELETE FROM slack_workspaces WHERE id = $1", workspace_id).execute(db).await?;
    Ok(())
}

pub async fn find_app(db: impl PgExecutor<'_>, id: Uuid) -> Result<Option<App>> {
    Ok(query_apps!("WHERE app.id = $1", id).fetch_optional(db).await?)
}

pub async fn get_app(db: impl PgExecutor<'_>, id: Uuid) -> Result<App> {
    Ok(query_apps!("WHERE app.id = $1", id).fetch_one(db).await?)
}

pub async fn find_app_by_app_id(db: impl PgExecutor<'_>, app_id: &str) -> Result<Option<App>> {
    Ok(query_apps!("WHERE app.app_id = $1", app_id).fetch_optional(db).await?)
}

pub async fn find_app_by_bot_user(
    db: impl PgExecutor<'_>,
    team_id: &str,
    bot_user_id: &str,
) -> Result<Option<App>> {
    let query = query_apps!("WHERE workspace.team_id = $1 AND app.bot_user_id = $2", team_id, bot_user_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_bot_app(db: impl PgExecutor<'_>, bot_id: Uuid, team_id: &str) -> Result<Option<App>> {
    let query = query_apps!("WHERE app.bot_id = $1 AND workspace.team_id = $2", bot_id, team_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn get_bot_app(db: impl PgExecutor<'_>, bot_id: Uuid, team_id: &str) -> Result<App> {
    find_bot_app(db, bot_id, team_id).await?.ok_or_else(|| sqlx::Error::RowNotFound.into())
}

pub async fn find_installed_app(db: impl PgExecutor<'_>, team_id: &str) -> Result<Option<App>> {
    let query = query_apps!(
        "WHERE workspace.team_id = $1 AND app.status IN ('INSTALLED', 'OUTDATED')
            AND app.bot_token_sealed IS NOT NULL
        ORDER BY app.created_at LIMIT 1",
        team_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_apps(db: impl PgExecutor<'_>) -> Result<Vec<App>> {
    Ok(query_apps!("ORDER BY app.created_at").fetch_all(db).await?)
}

pub async fn list_bot_apps(db: impl PgExecutor<'_>, bot_id: Uuid) -> Result<Vec<App>> {
    Ok(query_apps!("WHERE app.bot_id = $1 ORDER BY app.created_at", bot_id).fetch_all(db).await?)
}

pub async fn list_workspace_apps(db: impl PgExecutor<'_>, workspace_id: Uuid) -> Result<Vec<App>> {
    Ok(query_apps!("WHERE app.workspace_id = $1 ORDER BY app.created_at", workspace_id).fetch_all(db).await?)
}

pub async fn list_undeleted_apps(db: impl PgExecutor<'_>) -> Result<Vec<App>> {
    let query = query_apps!("WHERE app.status = 'AWAITING_DELETION' ORDER BY app.created_at");
    Ok(query.fetch_all(db).await?)
}

pub async fn exists_workspace_app(db: impl PgExecutor<'_>, workspace_id: Uuid) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (SELECT FROM slack_apps WHERE workspace_id = $1) AS "exists!""#,
        workspace_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_signing_secrets(db: impl PgExecutor<'_>) -> Result<Vec<String>> {
    let query = query_scalar!(
        r#"SELECT signing_secret_sealed AS "sealed!" FROM slack_apps WHERE signing_secret_sealed IS NOT NULL"#
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn exists_app_awaiting_secret(db: impl PgExecutor<'_>) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT FROM slack_apps
            WHERE signing_secret_sealed IS NULL AND status = 'PENDING'
                AND updated_at > now() - interval '10 minutes'
        ) AS "exists!""#
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn create_pending_app(db: impl PgExecutor<'_>, bot_id: Uuid, workspace_id: Uuid) -> Result {
    let query = query!(
        "INSERT INTO slack_apps (id, bot_id, workspace_id, status, created_at, updated_at)
        VALUES ($1, $2, $3, 'PENDING', now(), now())
        ON CONFLICT (bot_id, workspace_id) DO UPDATE
            SET status = 'PENDING', failure_reason = NULL, updated_at = now()
            WHERE slack_apps.app_id IS NULL",
        Uuid::now_v7(),
        bot_id,
        workspace_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_app_credentials(
    db: impl PgExecutor<'_>,
    id: Uuid,
    credentials: &AppCredentials,
) -> Result<bool> {
    let query = query!(
        "UPDATE slack_apps
        SET status = 'CREATED', failure_reason = NULL, app_id = $2, client_id = $3,
            client_secret_sealed = $4, signing_secret_sealed = $5, manifest_digest = $6, updated_at = now()
        WHERE id = $1",
        id,
        credentials.app_id,
        credentials.client_id,
        credentials.client_secret_sealed,
        credentials.signing_secret_sealed,
        credentials.manifest_digest
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_app_failed(db: impl PgExecutor<'_>, id: Uuid, reason: &str) -> Result {
    let query = query!(
        "UPDATE slack_apps SET status = 'FAILED', failure_reason = $2, updated_at = now() WHERE id = $1",
        id,
        reason
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_app_awaiting_deletion(db: impl PgExecutor<'_>, id: Uuid, reason: Option<&str>) -> Result {
    let query = query!(
        "UPDATE slack_apps
        SET status = 'AWAITING_DELETION', failure_reason = coalesce($2, failure_reason),
            client_secret_sealed = NULL, signing_secret_sealed = NULL, bot_token_sealed = NULL,
            updated_at = now()
        WHERE id = $1",
        id,
        reason
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_app_manifest(
    db: impl PgExecutor<'_>,
    id: Uuid,
    digest: &str,
    status: SlackAppStatus,
) -> Result {
    let query = query!(
        "UPDATE slack_apps SET manifest_digest = $2, status = $3, updated_at = now()
        WHERE id = $1 AND status <> 'AWAITING_DELETION'",
        id,
        digest,
        status as _
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_app_icon(db: impl PgExecutor<'_>, id: Uuid, digest: &str) -> Result {
    query!("UPDATE slack_apps SET icon_digest = $2, updated_at = now() WHERE id = $1", id, digest)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn update_app_install(db: impl PgExecutor<'_>, id: Uuid, install_id: Uuid) -> Result<bool> {
    let query = query!(
        "UPDATE slack_apps SET install_id = gen_random_uuid()
        WHERE id = $1 AND install_id = $2 AND status <> 'AWAITING_DELETION'",
        id,
        install_id
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_app_installed(
    db: impl PgExecutor<'_>,
    id: Uuid,
    bot_token_sealed: &str,
    bot_user_id: &str,
) -> Result {
    let query = query!(
        "UPDATE slack_apps
        SET status = 'INSTALLED', failure_reason = NULL, bot_token_sealed = $2, bot_user_id = $3, updated_at = now()
        WHERE id = $1",
        id,
        bot_token_sealed,
        bot_user_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_app_uninstalled(db: impl PgExecutor<'_>, app_id: &str) -> Result {
    let query = query!(
        "UPDATE slack_apps SET status = 'CREATED', bot_token_sealed = NULL, updated_at = now()
        WHERE app_id = $1 AND status <> 'AWAITING_DELETION'",
        app_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_app(db: impl PgExecutor<'_>, id: Uuid) -> Result<bool> {
    let deleted = query!("DELETE FROM slack_apps WHERE id = $1", id).execute(db).await?;
    Ok(deleted.rows_affected() > 0)
}

pub async fn find_member(
    db: impl PgExecutor<'_>,
    team_id: &str,
    user_id: &str,
) -> Result<Option<KnownMember>> {
    let query = query_as!(
        KnownMember,
        "SELECT confirmed, recheck_at FROM slack_members WHERE team_id = $1 AND user_id = $2",
        team_id,
        user_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_member(
    db: impl PgExecutor<'_>,
    team_id: &str,
    user_id: &str,
    confirmed: bool,
    recheck_at: DateTime<Utc>,
) -> Result {
    let query = query!(
        "INSERT INTO slack_members (team_id, user_id, confirmed, recheck_at) VALUES ($1, $2, $3, $4)
        ON CONFLICT (team_id, user_id) DO UPDATE
            SET confirmed = excluded.confirmed, recheck_at = excluded.recheck_at",
        team_id,
        user_id,
        confirmed,
        recheck_at
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_members(db: impl PgExecutor<'_>, team_id: &str) -> Result {
    query!("DELETE FROM slack_members WHERE team_id = $1", team_id).execute(db).await?;
    Ok(())
}

pub async fn create_turn_message(db: impl PgExecutor<'_>, message: &TurnMessage<'_>) -> Result {
    let query = query!(
        "INSERT INTO slack_turn_messages
            (id, team_id, channel_id, ts, bot_id, initiator_user_id, reply_to_request_id, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, now())
        ON CONFLICT (team_id, channel_id, ts) DO NOTHING",
        Uuid::now_v7(),
        message.team_id,
        message.channel_id,
        message.ts,
        message.bot_id,
        message.initiator_user_id,
        message.reply_to_request_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn find_message_initiator(
    db: impl PgExecutor<'_>,
    team_id: &str,
    channel_id: &str,
    ts: &str,
) -> Result<Option<Uuid>> {
    let query = query_scalar!(
        "SELECT initiator_user_id FROM slack_turn_messages
        WHERE team_id = $1 AND channel_id = $2 AND ts = $3",
        team_id,
        channel_id,
        ts
    );
    Ok(query.fetch_optional(db).await?.flatten())
}

pub async fn find_reply_target(
    db: impl PgExecutor<'_>,
    app_id: &str,
    channel_id: &str,
    ts: &str,
    user_id: &str,
) -> Result<Option<ReplyTarget>> {
    let query = query_as!(
        ReplyTarget,
        r#"SELECT message.bot_id, message.reply_to_request_id AS "request_id!"
        FROM slack_turn_messages AS message
        JOIN slack_apps AS app ON app.bot_id = message.bot_id
        JOIN slack_workspaces AS workspace
            ON workspace.id = app.workspace_id AND workspace.team_id = message.team_id
        WHERE app.app_id = $1 AND app.bot_user_id <> $4 AND app.status IN ('INSTALLED', 'OUTDATED')
            AND message.channel_id = $2 AND message.ts = $3 AND message.reply_to_request_id IS NOT NULL"#,
        app_id,
        channel_id,
        ts,
        user_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_answered_call(
    db: impl PgExecutor<'_>,
    operation_id: Uuid,
) -> Result<Option<Vec<PluginEvent>>> {
    let query = query_scalar!(
        r#"SELECT events AS "events: Json<Vec<PluginEvent>>" FROM slack_answered_calls
        WHERE operation_id = $1"#,
        operation_id
    );
    Ok(query.fetch_optional(db).await?.map(|events| events.0))
}

pub async fn create_answered_call(
    db: impl PgExecutor<'_>,
    operation_id: Uuid,
    events: &[PluginEvent],
) -> Result {
    let query = query!(
        "INSERT INTO slack_answered_calls (operation_id, events) VALUES ($1, $2)",
        operation_id,
        Json(events) as _
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_answered_calls(db: impl PgExecutor<'_>, before: DateTime<Utc>) -> Result {
    query!("DELETE FROM slack_answered_calls WHERE answered_at < $1", before).execute(db).await?;
    Ok(())
}
