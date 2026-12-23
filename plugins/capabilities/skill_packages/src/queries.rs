use chrono::{DateTime, Utc};
use sqlx::{query, query_as, query_scalar};
use tanuki::prelude::*;

use crate::archive::{ImportedPackage, ImportedSkill};
use crate::models::{PackageSkill, SkillPackage};
use crate::schema::PackageCreate;

pub async fn list_packages(db: &Db) -> Result<Vec<SkillPackage>> {
    let query = query_as!(SkillPackage, "SELECT * FROM skill_packages ORDER BY repository, directory");
    Ok(query.fetch_all(db).await?)
}

pub async fn list_packages_for_update(db: &Db) -> Result<Vec<SkillPackage>> {
    let query = query_as!(SkillPackage, "SELECT * FROM skill_packages ORDER BY id FOR UPDATE");
    Ok(query.fetch_all(db).await?)
}

pub async fn find_package(db: &Db, package_id: Uuid) -> Result<Option<SkillPackage>> {
    let query = query_as!(SkillPackage, "SELECT * FROM skill_packages WHERE id = $1", package_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_package_for_update(db: &Db, package_id: Uuid) -> Result<Option<SkillPackage>> {
    let query = query_as!(SkillPackage, "SELECT * FROM skill_packages WHERE id = $1 FOR UPDATE", package_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn create_package(
    db: &Db,
    draft: &PackageCreate,
    credential: Option<&str>,
) -> Result<Option<Uuid>> {
    let query = query_scalar!(
        "INSERT INTO skill_packages (id, repository, directory, credential, releases_only, skipped)
        VALUES ($1, $2, $3, $4, $5, 0)
        ON CONFLICT (repository, directory) DO NOTHING
        RETURNING id",
        Uuid::now_v7(),
        draft.repository.as_str(),
        draft.directory.as_str(),
        credential,
        draft.releases_only
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_request(db: &Db, package_id: Uuid, request_id: Uuid, credential: Option<&str>) -> Result {
    let query = query!(
        "UPDATE skill_packages
        SET request_id = $2, credential = coalesce($3, credential), error = NULL
        WHERE id = $1",
        package_id,
        request_id,
        credential
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_check(
    db: &Db,
    package_id: Uuid,
    checked_at: DateTime<Utc>,
    revision: Option<&str>,
    error: Option<&str>,
) -> Result {
    let query = query!(
        "UPDATE skill_packages
        SET request_id = NULL, checked_at = $2, checked_revision = $3, error = $4
        WHERE id = $1",
        package_id,
        checked_at,
        revision,
        error
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_package(db: &Db, package_id: Uuid, revision: &str, imported: &ImportedPackage) -> Result {
    let query = query!(
        "UPDATE skill_packages
        SET revision = $2, name = $3, version = $4, skipped = $5,
            available_revision = NULL, available_version = NULL
        WHERE id = $1",
        package_id,
        revision,
        imported.name,
        imported.version,
        i32::try_from(imported.skipped).unwrap_or(i32::MAX)
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_available(
    db: &Db,
    package_id: Uuid,
    revision: Option<&str>,
    version: Option<&str>,
) -> Result {
    let query = query!(
        "UPDATE skill_packages SET available_revision = $2, available_version = $3 WHERE id = $1",
        package_id,
        revision,
        version
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_package(db: &Db, package_id: Uuid) -> Result<bool> {
    let query = query!("DELETE FROM skill_packages WHERE id = $1", package_id);
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn list_skills(db: &Db) -> Result<Vec<PackageSkill>> {
    let query = query_as!(
        PackageSkill,
        "SELECT package_id, name, description, enabled FROM package_skills ORDER BY name"
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_skill(db: &Db, package_id: Uuid, name: &str) -> Result<Option<PackageSkill>> {
    let query = query_as!(
        PackageSkill,
        "SELECT package_id, name, description, enabled FROM package_skills
        WHERE package_id = $1 AND name = $2",
        package_id,
        name
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn create_skill(db: &Db, package_id: Uuid, skill: &ImportedSkill, enabled: bool) -> Result {
    let skill_id = Uuid::now_v7();
    let query = query!(
        "INSERT INTO package_skills (id, package_id, name, description, enabled)
        VALUES ($1, $2, $3, $4, $5)",
        skill_id,
        package_id,
        skill.name.as_str(),
        skill.description,
        enabled
    );
    query.execute(db).await?;

    let paths: Vec<_> = skill.files.keys().cloned().collect();
    let contents: Vec<_> = skill.files.values().cloned().collect();
    let query = query!(
        "INSERT INTO package_skill_files (skill_id, path, content)
        SELECT $1, path, content FROM unnest($2::text[], $3::bytea[]) AS files (path, content)",
        skill_id,
        &paths,
        &contents
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_skill(db: &Db, package_id: Uuid, name: &str, enabled: bool) -> Result {
    let query = query!(
        "UPDATE package_skills SET enabled = $3 WHERE package_id = $1 AND name = $2",
        package_id,
        name,
        enabled
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_skills(db: &Db, package_id: Uuid) -> Result<Vec<PackageSkill>> {
    let query = query_as!(
        PackageSkill,
        "DELETE FROM package_skills WHERE package_id = $1 RETURNING package_id, name, description, enabled",
        package_id
    );
    Ok(query.fetch_all(db).await?)
}

pub struct EnabledSkill {
    pub package: Option<String>,
    pub name: String,
    pub description: String,
}

pub async fn list_enabled_skills(db: &Db) -> Result<Vec<EnabledSkill>> {
    let query = query_as!(
        EnabledSkill,
        "SELECT package.name AS package, skill.name, skill.description
        FROM package_skills AS skill
        JOIN skill_packages AS package ON package.id = skill.package_id
        WHERE skill.enabled
        ORDER BY package.name, skill.name"
    );
    Ok(query.fetch_all(db).await?)
}

pub struct EnabledFile {
    pub skill: String,
    pub path: String,
    pub content: Vec<u8>,
}

pub async fn list_enabled_files(db: &Db) -> Result<Vec<EnabledFile>> {
    let query = query_as!(
        EnabledFile,
        "SELECT skill.name AS skill, file.path, file.content
        FROM package_skills AS skill
        JOIN package_skill_files AS file ON file.skill_id = skill.id
        WHERE skill.enabled"
    );
    Ok(query.fetch_all(db).await?)
}
