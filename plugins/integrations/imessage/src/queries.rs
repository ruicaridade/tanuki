use chrono::{DateTime, Utc};
use sqlx::{PgExecutor, Result, query, query_as, query_scalar};
use uuid::Uuid;

use crate::models::{Account, ConnectedBot};

pub async fn list_bots(db: impl PgExecutor<'_>) -> Result<Vec<ConnectedBot>> {
    let query = query_as!(
        ConnectedBot,
        "SELECT bot_id, connection_id, project_id, destination_id, secret_sealed, problem FROM imessage_bots ORDER BY bot_id"
    );
    query.fetch_all(db).await
}

pub async fn find_bot(db: impl PgExecutor<'_>, bot_id: Uuid) -> Result<Option<ConnectedBot>> {
    let query = query_as!(
        ConnectedBot,
        "SELECT bot_id, connection_id, project_id, destination_id, secret_sealed, problem FROM imessage_bots WHERE bot_id = $1",
        bot_id
    );
    query.fetch_optional(db).await
}

pub async fn exists_other_bot(db: impl PgExecutor<'_>, project_id: &str, bot_id: Uuid) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM imessage_bots WHERE project_id = $1 AND bot_id <> $2
        ) AS "exists!""#,
        project_id,
        bot_id
    );
    query.fetch_one(db).await
}

pub async fn update_bot(db: impl PgExecutor<'_>, bot: &ConnectedBot, now: DateTime<Utc>) -> Result<()> {
    let query = query!(
        "INSERT INTO imessage_bots (bot_id, connection_id, project_id, destination_id, secret_sealed,
            problem, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        ON CONFLICT (bot_id) DO UPDATE SET connection_id = $2, project_id = $3, destination_id = $4,
            secret_sealed = $5, problem = $6, updated_at = $7",
        bot.bot_id,
        bot.connection_id,
        bot.project_id,
        bot.destination_id,
        bot.secret_sealed,
        bot.problem,
        now
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn list_sharing_bots(db: impl PgExecutor<'_>, connection_id: Uuid) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        "SELECT bot_id FROM imessage_bots WHERE connection_id = $1 ORDER BY bot_id",
        connection_id
    );
    query.fetch_all(db).await
}

pub async fn delete_bot(
    db: impl PgExecutor<'_>,
    bot_id: Uuid,
    connected_before: DateTime<Utc>,
) -> Result<Option<Uuid>> {
    let query = query_scalar!(
        "DELETE FROM imessage_bots WHERE bot_id = $1 AND updated_at < $2 RETURNING connection_id",
        bot_id,
        connected_before
    );
    query.fetch_optional(db).await
}

pub async fn list_accounts(db: impl PgExecutor<'_>, user_id: Uuid) -> Result<Vec<Account>> {
    let query = query_as!(
        Account,
        "SELECT handle, user_id, linked_at FROM imessage_accounts WHERE user_id = $1 ORDER BY linked_at",
        user_id
    );
    query.fetch_all(db).await
}

pub async fn find_account_owner(db: impl PgExecutor<'_>, handle: &str) -> Result<Option<Uuid>> {
    let query = query_scalar!("SELECT user_id FROM imessage_accounts WHERE handle = $1", handle);
    query.fetch_optional(db).await
}

pub async fn update_account(db: impl PgExecutor<'_>, account: &Account) -> Result<()> {
    let query = query!(
        "INSERT INTO imessage_accounts (handle, user_id, linked_at) VALUES ($1, $2, $3)
        ON CONFLICT (handle) DO UPDATE SET user_id = $2, linked_at = $3",
        account.handle,
        account.user_id,
        account.linked_at
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_account(db: impl PgExecutor<'_>, user_id: Uuid, handle: &str) -> Result<bool> {
    let query = query!("DELETE FROM imessage_accounts WHERE handle = $1 AND user_id = $2", handle, user_id);
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_link(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    digest: &str,
    expires_at: DateTime<Utc>,
) -> Result<()> {
    let query = query!(
        "INSERT INTO imessage_links (user_id, digest, expires_at) VALUES ($1, $2, $3)
        ON CONFLICT (user_id) DO UPDATE SET digest = $2, expires_at = $3",
        user_id,
        digest,
        expires_at
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn exists_link(db: impl PgExecutor<'_>, digest: &str, now: DateTime<Utc>) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM imessage_links WHERE digest = $1 AND expires_at > $2
        ) AS "exists!""#,
        digest,
        now
    );
    query.fetch_one(db).await
}

pub async fn delete_link(db: impl PgExecutor<'_>, digest: &str) -> Result<Option<Uuid>> {
    let query = query_scalar!("DELETE FROM imessage_links WHERE digest = $1 RETURNING user_id", digest);
    query.fetch_optional(db).await
}
