use chrono::{DateTime, Utc};
use sqlx::{PgExecutor, query, query_as, query_scalar};
use uuid::Uuid;

use crate::errors::Result;
use crate::models::{Account, ConnectedBot};

pub async fn list_bots(db: impl PgExecutor<'_>) -> Result<Vec<ConnectedBot>> {
    let query = query_as!(
        ConnectedBot,
        "SELECT bot_id, connection_id, telegram_id, username, problem, updated_at
        FROM telegram_bots ORDER BY bot_id"
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_bot(db: impl PgExecutor<'_>, bot_id: Uuid) -> Result<Option<ConnectedBot>> {
    let query = query_as!(
        ConnectedBot,
        "SELECT bot_id, connection_id, telegram_id, username, problem, updated_at
        FROM telegram_bots WHERE bot_id = $1",
        bot_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn exists_other_bot(db: impl PgExecutor<'_>, telegram_id: i64, bot_id: Uuid) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM telegram_bots WHERE telegram_id = $1 AND bot_id <> $2
        ) AS "exists!""#,
        telegram_id,
        bot_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_bot(db: impl PgExecutor<'_>, bot: &ConnectedBot) -> Result {
    let query = query!(
        "INSERT INTO telegram_bots (bot_id, connection_id, telegram_id, username, problem, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6)
        ON CONFLICT (bot_id) DO UPDATE SET connection_id = $2, telegram_id = $3, username = $4,
            problem = $5, updated_at = $6",
        bot.bot_id,
        bot.connection_id,
        bot.telegram_id,
        bot.username,
        bot.problem,
        bot.updated_at
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_bot(db: impl PgExecutor<'_>, bot_id: Uuid, connected_before: DateTime<Utc>) -> Result {
    let query =
        query!("DELETE FROM telegram_bots WHERE bot_id = $1 AND updated_at < $2", bot_id, connected_before);
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_other_bots(db: impl PgExecutor<'_>, connected: &[Uuid]) -> Result {
    query!("DELETE FROM telegram_bots WHERE bot_id <> ALL($1)", connected).execute(db).await?;
    Ok(())
}

pub async fn list_accounts(db: impl PgExecutor<'_>, user_id: Uuid) -> Result<Vec<Account>> {
    let query = query_as!(
        Account,
        "SELECT telegram_id, user_id, name, linked_at FROM telegram_accounts
        WHERE user_id = $1 ORDER BY linked_at",
        user_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_account_owner(db: impl PgExecutor<'_>, telegram_id: i64) -> Result<Option<Uuid>> {
    let query = query_scalar!("SELECT user_id FROM telegram_accounts WHERE telegram_id = $1", telegram_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_account(db: impl PgExecutor<'_>, account: &Account) -> Result {
    let query = query!(
        "INSERT INTO telegram_accounts (telegram_id, user_id, name, linked_at) VALUES ($1, $2, $3, $4)
        ON CONFLICT (telegram_id) DO UPDATE SET user_id = $2, name = $3, linked_at = $4",
        account.telegram_id,
        account.user_id,
        account.name,
        account.linked_at
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_account(db: impl PgExecutor<'_>, user_id: Uuid, telegram_id: i64) -> Result<bool> {
    let query =
        query!("DELETE FROM telegram_accounts WHERE telegram_id = $1 AND user_id = $2", telegram_id, user_id);
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_link(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    digest: &str,
    expires_at: DateTime<Utc>,
) -> Result {
    let query = query!(
        "INSERT INTO telegram_links (user_id, digest, expires_at) VALUES ($1, $2, $3)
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
            SELECT 1 FROM telegram_links WHERE digest = $1 AND expires_at > $2
        ) AS "exists!""#,
        digest,
        now
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn delete_link(db: impl PgExecutor<'_>, digest: &str) -> Result<Option<Uuid>> {
    let query = query_scalar!("DELETE FROM telegram_links WHERE digest = $1 RETURNING user_id", digest);
    Ok(query.fetch_optional(db).await?)
}
