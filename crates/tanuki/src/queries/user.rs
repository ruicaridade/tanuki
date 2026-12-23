use sqlx::query_as;
use uuid::Uuid;

use crate::db::Db;
use crate::error::Result;
use crate::models::User;

pub async fn find_user(db: &Db, user_id: Uuid) -> Result<Option<User>> {
    let query = query_as!(User, "SELECT id, email, created_at FROM users WHERE id = $1", user_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn get_user(db: &Db, user_id: Uuid) -> Result<User> {
    find_user(db, user_id).await?.ok_or_else(|| sqlx::Error::RowNotFound.into())
}

pub async fn find_user_by_email(db: &Db, email: &str) -> Result<Option<User>> {
    let query = query_as!(User, "SELECT id, email, created_at FROM users WHERE email = $1", email);
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_user_by_identity(db: &Db, plugin: &str, external_id: &str) -> Result<Option<User>> {
    let query = query_as!(
        User,
        "SELECT users.id, users.email, users.created_at FROM users
        JOIN identities ON identities.user_id = users.id
        WHERE identities.plugin = $1 AND identities.external_id = $2",
        plugin,
        external_id
    );
    Ok(query.fetch_optional(db).await?)
}
