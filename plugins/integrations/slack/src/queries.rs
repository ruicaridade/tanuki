use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{PgExecutor, query, query_as, query_scalar};
use tanuki_plugin::protocol::PluginEvent;
use uuid::Uuid;

use crate::errors::Result;
use crate::models::{
    App, CreatedApp, DisconnectedApp, KnownMember, ListeningApp, ReceivedEvent, ReplyTarget, TurnMessage,
    Workspace, WorkspaceTokens,
};
use crate::schema::SlackAppStatus;

macro_rules! query_apps {
    ($rest:literal $(, $value:expr)* $(,)?) => {
        query_as!(
            App,
            r#"SELECT app.id, app.bot_id, app.workspace_id, workspace.team_id, app.status AS "status: _",
                app.failure_reason, app.app_id, app.app_token_sealed, app.socket_mode, app.connected_at,
                app.connection_error, app.needs_person_since, app.manifest_digest, app.icon_digest, app.bot_token_sealed,
                app.bot_user_id, app.updated_at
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

pub async fn exists_workspace_app(db: impl PgExecutor<'_>, workspace_id: Uuid) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (SELECT FROM slack_apps WHERE workspace_id = $1) AS "exists!""#,
        workspace_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_listening_apps(db: impl PgExecutor<'_>) -> Result<Vec<ListeningApp>> {
    let query = query_as!(
        ListeningApp,
        r#"SELECT id, app_id AS "app_id!", app_token_sealed AS "app_token_sealed!" FROM slack_apps
        WHERE status IN ('INSTALLED', 'OUTDATED') AND socket_mode AND app_id IS NOT NULL
            AND app_token_sealed IS NOT NULL AND bot_token_sealed IS NOT NULL
        ORDER BY created_at"#
    );
    Ok(query.fetch_all(db).await?)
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

pub async fn update_app_created(db: impl PgExecutor<'_>, id: Uuid, created: &CreatedApp) -> Result<bool> {
    let query = query!(
        "UPDATE slack_apps
        SET status = 'CREATED', failure_reason = NULL, app_id = $2, app_token_sealed = $3,
            manifest_digest = $4, socket_mode = true, updated_at = now()
        WHERE id = $1",
        id,
        created.app_id,
        created.app_token_sealed,
        created.manifest_digest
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
            client_secret_sealed = NULL, signing_secret_sealed = NULL, app_token_sealed = NULL,
            bot_token_sealed = NULL, connected_at = NULL, connection_error = NULL,
            needs_person_since = NULL, disconnection_reported = false, updated_at = now()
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
        "UPDATE slack_apps
        SET manifest_digest = $2, status = $3, socket_mode = true, client_secret_sealed = NULL,
            signing_secret_sealed = NULL,
            connection_error = CASE WHEN socket_mode THEN connection_error END,
            needs_person_since = CASE WHEN socket_mode THEN needs_person_since END, updated_at = now()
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

pub async fn update_app_token(db: impl PgExecutor<'_>, id: Uuid, app_token_sealed: &str) -> Result<bool> {
    let query = query!(
        "UPDATE slack_apps
        SET app_token_sealed = $2, connected_at = NULL, connection_error = NULL,
            needs_person_since = NULL, disconnection_reported = false, updated_at = now()
        WHERE id = $1 AND status <> 'AWAITING_DELETION'",
        id,
        app_token_sealed
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_app_token_refused(
    db: impl PgExecutor<'_>,
    app: &ListeningApp,
    connection_error: &str,
) -> Result {
    let query = query!(
        "UPDATE slack_apps SET app_token_sealed = NULL, connected_at = NULL, connection_error = $3,
            needs_person_since = coalesce(needs_person_since, now())
        WHERE id = $1 AND app_token_sealed = $2",
        app.id,
        app.app_token_sealed,
        connection_error
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_app_connected(db: impl PgExecutor<'_>, app: &ListeningApp) -> Result {
    let query = query!(
        "UPDATE slack_apps SET connected_at = now(), connection_error = NULL
        WHERE id = $1 AND app_token_sealed = $2",
        app.id,
        app.app_token_sealed
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_app_disconnected(
    db: impl PgExecutor<'_>,
    app: &ListeningApp,
    connection_error: &str,
    needs_person: bool,
) -> Result {
    let query = query!(
        "UPDATE slack_apps SET connected_at = NULL, connection_error = $3,
            needs_person_since = CASE
                WHEN $4 OR disconnection_reported THEN coalesce(needs_person_since, now())
            END
        WHERE id = $1 AND app_token_sealed = $2 AND status IN ('INSTALLED', 'OUTDATED')",
        app.id,
        app.app_token_sealed,
        connection_error,
        needs_person
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_app_switch_failed(db: impl PgExecutor<'_>, id: Uuid, connection_error: &str) -> Result {
    let query = query!(
        "UPDATE slack_apps
        SET connection_error = $2, needs_person_since = coalesce(needs_person_since, now())
        WHERE id = $1 AND NOT socket_mode AND status <> 'AWAITING_DELETION'",
        id,
        connection_error
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_apps_disconnected(db: impl PgExecutor<'_>) -> Result {
    let query = query!(
        "UPDATE slack_apps
        SET connected_at = NULL,
            needs_person_since = CASE WHEN connected_at IS NULL THEN needs_person_since END"
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_apps_missing_token(db: impl PgExecutor<'_>) -> Result {
    let query = query!(
        "UPDATE slack_apps SET needs_person_since = now()
        WHERE needs_person_since IS NULL AND app_token_sealed IS NULL
            AND status IN ('INSTALLED', 'OUTDATED')"
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_apps_recovered(db: impl PgExecutor<'_>, connected_before: DateTime<Utc>) -> Result {
    let query = query!(
        "UPDATE slack_apps SET needs_person_since = NULL, disconnection_reported = false
        WHERE connected_at < $1 AND (needs_person_since IS NOT NULL OR disconnection_reported)",
        connected_before
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn list_disconnected_apps(
    db: impl PgExecutor<'_>,
    needed_before: DateTime<Utc>,
) -> Result<Vec<DisconnectedApp>> {
    let query = query_as!(
        DisconnectedApp,
        r#"SELECT app.id, app.bot_id, workspace.team_id, app.app_id AS "app_id!", app.connection_error,
            coalesce(app.installer_user_id, workspace.user_id) AS "responsible_user_id!",
            app.needs_person_since AS "needs_person_since!"
        FROM slack_apps AS app
        JOIN slack_workspaces AS workspace ON workspace.id = app.workspace_id
        WHERE app.needs_person_since < $1 AND NOT app.disconnection_reported
            AND app.connected_at IS NULL AND app.app_id IS NOT NULL
        ORDER BY app.created_at"#,
        needed_before
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_installed_apps(db: impl PgExecutor<'_>, team_id: &str) -> Result<Vec<App>> {
    let query = query_apps!(
        "WHERE workspace.team_id = $1 AND app.status IN ('INSTALLED', 'OUTDATED')
            AND app.bot_token_sealed IS NOT NULL
        ORDER BY app.created_at",
        team_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_apps_by_app_ids(db: impl PgExecutor<'_>, app_ids: &[String]) -> Result<Vec<App>> {
    let query = query_apps!("WHERE app.app_id = ANY($1) ORDER BY app.created_at", app_ids);
    Ok(query.fetch_all(db).await?)
}

pub async fn update_app_disconnection_reported(
    db: impl PgExecutor<'_>,
    app: &DisconnectedApp,
) -> Result<bool> {
    let query = query!(
        "UPDATE slack_apps SET disconnection_reported = true
        WHERE id = $1 AND needs_person_since = $2 AND connected_at IS NULL AND NOT disconnection_reported",
        app.id,
        app.needs_person_since
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_app_bot_token_refused(
    db: impl PgExecutor<'_>,
    id: Uuid,
    bot_token_sealed: &str,
    connection_error: &str,
) -> Result {
    let query = query!(
        "UPDATE slack_apps
        SET status = 'CREATED', bot_token_sealed = NULL, connected_at = NULL, connection_error = $3,
            needs_person_since = coalesce(needs_person_since, now()), updated_at = now()
        WHERE id = $1 AND bot_token_sealed = $2 AND status IN ('INSTALLED', 'OUTDATED')",
        id,
        bot_token_sealed,
        connection_error
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_app_installed(
    db: impl PgExecutor<'_>,
    id: Uuid,
    bot_token_sealed: &str,
    bot_user_id: &str,
    installer_user_id: Option<&str>,
) -> Result<bool> {
    let query = query!(
        "UPDATE slack_apps
        SET status = 'INSTALLED', failure_reason = NULL, bot_token_sealed = $2, bot_user_id = $3,
            installer_user_id = $4,
            connection_error = CASE WHEN status <> 'CREATED' THEN connection_error END,
            needs_person_since = CASE WHEN status <> 'CREATED' THEN needs_person_since END,
            disconnection_reported = disconnection_reported AND status <> 'CREATED', updated_at = now()
        WHERE id = $1 AND status <> 'AWAITING_DELETION'",
        id,
        bot_token_sealed,
        bot_user_id,
        installer_user_id
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_app_uninstalled(db: impl PgExecutor<'_>, app_id: &str) -> Result {
    let query = query!(
        "UPDATE slack_apps
        SET status = 'CREATED', bot_token_sealed = NULL, connected_at = NULL, connection_error = NULL,
            needs_person_since = NULL, disconnection_reported = false, updated_at = now()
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

pub async fn create_received_event(db: impl PgExecutor<'_>, key: &str, event: &PluginEvent) -> Result {
    let query = query!(
        "INSERT INTO slack_received_events (key, event) VALUES ($1, $2) ON CONFLICT (key) DO NOTHING",
        key,
        Json(event) as _
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn list_received_events(db: impl PgExecutor<'_>, limit: i64) -> Result<Vec<ReceivedEvent>> {
    let query = query_as!(
        ReceivedEvent,
        r#"SELECT id, event AS "event: _" FROM slack_received_events ORDER BY id LIMIT $1"#,
        limit
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn delete_received_events(db: impl PgExecutor<'_>, ids: &[i64]) -> Result {
    query!("DELETE FROM slack_received_events WHERE id = ANY($1)", ids).execute(db).await?;
    Ok(())
}
