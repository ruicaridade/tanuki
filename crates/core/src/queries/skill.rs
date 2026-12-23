use sqlx::{query, query_as, query_scalar};
use tanuki::Result;
use tanuki::db::Db;
use uuid::Uuid;

use crate::models::{Skill, SkillContent};

pub struct NamedContent {
    pub skill: String,
    pub path: String,
    pub content: Vec<u8>,
}

pub async fn list_skills(db: &Db, bot_id: Uuid) -> Result<Vec<Skill>> {
    let query = query_as!(
        Skill,
        r#"SELECT id, name, description, updated_at,
            (
                SELECT COALESCE(jsonb_agg(files ORDER BY files.path), '[]')
                FROM (SELECT path, size, updated_at FROM bot_skill_files WHERE skill_id = skills.id) AS files
            ) AS "files!: _"
        FROM bot_skills AS skills WHERE bot_id = $1 ORDER BY name"#,
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_skill(db: &Db, bot_id: Uuid, name: &str) -> Result<Option<Skill>> {
    let query = query_as!(
        Skill,
        r#"SELECT id, name, description, updated_at,
            (
                SELECT COALESCE(jsonb_agg(files ORDER BY files.path), '[]')
                FROM (SELECT path, size, updated_at FROM bot_skill_files WHERE skill_id = skills.id) AS files
            ) AS "files!: _"
        FROM bot_skills AS skills WHERE bot_id = $1 AND name = $2"#,
        bot_id,
        name
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_skill_contents(db: &Db, bot_id: Uuid) -> Result<Vec<NamedContent>> {
    let query = query_as!(
        NamedContent,
        "SELECT skills.name AS skill, files.path, files.content
        FROM bot_skills AS skills JOIN bot_skill_files AS files ON files.skill_id = skills.id
        WHERE skills.bot_id = $1",
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_skill_content(db: &Db, skill_id: Uuid, path: &str) -> Result<Option<SkillContent>> {
    let query = query_as!(
        SkillContent,
        "SELECT content, size, updated_at FROM bot_skill_files WHERE skill_id = $1 AND path = $2",
        skill_id,
        path
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn create_skill(
    db: &Db,
    bot_id: Uuid,
    name: &str,
    description: &str,
    updated_by: Option<Uuid>,
) -> Result<Uuid> {
    let query = query_scalar!(
        "INSERT INTO bot_skills (id, bot_id, name, description, updated_by) VALUES ($1, $2, $3, $4, $5)
        RETURNING id",
        Uuid::now_v7(),
        bot_id,
        name,
        description,
        updated_by
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_skill(db: &Db, skill_id: Uuid, description: &str, updated_by: Option<Uuid>) -> Result {
    let query = query!(
        "UPDATE bot_skills SET description = $2, updated_by = $3, updated_at = now() WHERE id = $1",
        skill_id,
        description,
        updated_by
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_skill(db: &Db, skill_id: Uuid) -> Result {
    query!("DELETE FROM bot_skills WHERE id = $1", skill_id).execute(db).await?;
    Ok(())
}

pub async fn update_skill_file(db: &Db, skill_id: Uuid, path: &str, content: &[u8]) -> Result {
    let query = query!(
        "INSERT INTO bot_skill_files AS files (id, skill_id, path, size, content)
        VALUES ($1, $2, $3, octet_length($4::bytea), $4)
        ON CONFLICT (skill_id, path) DO UPDATE
        SET size = excluded.size, content = excluded.content, updated_at = now()
        WHERE files.content <> excluded.content",
        Uuid::now_v7(),
        skill_id,
        path,
        content
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_skill_file(db: &Db, skill_id: Uuid, path: &str) -> Result {
    query!("DELETE FROM bot_skill_files WHERE skill_id = $1 AND path = $2", skill_id, path)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn delete_skill_files(db: &Db, skill_id: Uuid) -> Result {
    query!("DELETE FROM bot_skill_files WHERE skill_id = $1", skill_id).execute(db).await?;
    Ok(())
}
