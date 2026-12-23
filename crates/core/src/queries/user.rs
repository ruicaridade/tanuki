use sqlx::{query, query_as};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::models::User;
use tanuki::schema::identity::VerifiedIdentity;
use uuid::Uuid;

pub use tanuki::queries::user::*;

pub async fn get_user_by_email(db: &Db, email: &str) -> Result<User> {
    find_user_by_email(db, email).await?.ok_or_else(|| sqlx::Error::RowNotFound.into())
}

pub async fn get_user_for_update(db: &Db, user_id: Uuid) -> Result<User> {
    let query =
        query_as!(User, "SELECT id, email, created_at FROM users WHERE id = $1 FOR NO KEY UPDATE", user_id);
    Ok(query.fetch_one(db).await?)
}

pub async fn create_user(db: &Db, email: &str) -> Result<Option<User>> {
    let query = query_as!(
        User,
        "INSERT INTO users (id, email) VALUES ($1, $2) ON CONFLICT (email) DO NOTHING
        RETURNING id, email, created_at",
        Uuid::now_v7(),
        email
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_user_by_identity(db: &Db, identity: &VerifiedIdentity) -> Result<Option<User>> {
    let query = query_as!(
        User,
        "SELECT users.id, users.email, users.created_at
        FROM identities JOIN users ON users.id = identities.user_id
        WHERE identities.plugin = $1 AND identities.external_id = $2",
        identity.plugin.as_str(),
        identity.external_id.as_str()
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn create_identity(db: &Db, identity: &VerifiedIdentity, user: &User) -> Result<bool> {
    let query = query!(
        "INSERT INTO identities (id, plugin, external_id, user_id, email) VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (plugin, external_id) DO NOTHING",
        Uuid::now_v7(),
        identity.plugin.as_str(),
        identity.external_id.as_str(),
        user.id,
        user.email
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_changed_email(
    db: &Db,
    identity: &VerifiedIdentity,
    user: &User,
    email: &str,
) -> Result<bool> {
    let query = query!(
        "WITH changed AS (
            UPDATE identities SET email = $4
            WHERE plugin = $1 AND external_id = $2 AND email = $3
                AND NOT EXISTS (SELECT FROM users WHERE email = $4)
            RETURNING user_id
        )
        UPDATE users SET email = $4 FROM changed WHERE users.id = changed.user_id AND users.email = $3",
        identity.plugin.as_str(),
        identity.external_id.as_str(),
        user.email,
        email
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}
