use sqlx::{query, query_as, query_scalar};
use tanuki::Result;
use tanuki::db::Db;
use uuid::Uuid;

pub struct Team {
    pub id: Uuid,
    pub name: String,
    pub purpose: String,
    pub leader_id: Uuid,
}

pub struct TeamMember {
    pub team_id: Uuid,
    pub bot_id: Uuid,
    pub role: String,
}

pub async fn list_teams(db: &Db) -> Result<Vec<Team>> {
    let query = query_as!(Team, "SELECT id, name, purpose, leader_id FROM teams ORDER BY lower(name)");
    Ok(query.fetch_all(db).await?)
}

pub async fn list_led_teams(db: &Db, leader_id: Uuid) -> Result<Vec<Team>> {
    let query = query_as!(
        Team,
        "SELECT id, name, purpose, leader_id FROM teams WHERE leader_id = $1 ORDER BY lower(name)",
        leader_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_joined_teams(db: &Db, bot_id: Uuid) -> Result<Vec<Team>> {
    let query = query_as!(
        Team,
        "SELECT id, name, purpose, leader_id FROM teams JOIN team_members ON team_members.team_id = teams.id
        WHERE bot_id = $1 ORDER BY lower(name)",
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_team_names(db: &Db, bot_id: Uuid) -> Result<Vec<String>> {
    let query = query_scalar!(
        "SELECT name FROM teams JOIN team_members ON team_members.team_id = teams.id
        WHERE bot_id = $1 ORDER BY lower(name)",
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_team(db: &Db, team_id: Uuid) -> Result<Option<Team>> {
    let query = query_as!(Team, "SELECT id, name, purpose, leader_id FROM teams WHERE id = $1", team_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_team_by_name(db: &Db, name: &str) -> Result<Option<Team>> {
    let query =
        query_as!(Team, "SELECT id, name, purpose, leader_id FROM teams WHERE lower(name) = lower($1)", name);
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_team_for_update(db: &Db, name: &str) -> Result<Option<Team>> {
    let query = query_as!(
        Team,
        "SELECT id, name, purpose, leader_id FROM teams WHERE lower(name) = lower($1) FOR UPDATE",
        name
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn exists_team(db: &Db, name: &str) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM teams WHERE lower(name) = lower($1)) AS "exists!""#,
        name
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn exists_led_team(db: &Db, leader_id: Uuid) -> Result<bool> {
    let query =
        query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM teams WHERE leader_id = $1) AS "exists!""#, leader_id);
    Ok(query.fetch_one(db).await?)
}

pub async fn exists_member(db: &Db, bot_id: Uuid) -> Result<bool> {
    let query =
        query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM team_members WHERE bot_id = $1) AS "exists!""#, bot_id);
    Ok(query.fetch_one(db).await?)
}

pub async fn create_team(db: &Db, team: &Team) -> Result {
    let query = query!(
        "INSERT INTO teams (id, name, purpose, leader_id) VALUES ($1, $2, $3, $4)",
        team.id,
        team.name,
        team.purpose,
        team.leader_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_team(db: &Db, team: &Team) -> Result {
    let query = query!(
        "UPDATE teams SET name = $2, purpose = $3, leader_id = $4, updated_at = now() WHERE id = $1",
        team.id,
        team.name,
        team.purpose,
        team.leader_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_team(db: &Db, team_id: Uuid) -> Result {
    query!("DELETE FROM teams WHERE id = $1", team_id).execute(db).await?;
    Ok(())
}

pub async fn list_members(db: &Db, team_ids: &[Uuid]) -> Result<Vec<TeamMember>> {
    let query = query_as!(
        TeamMember,
        "SELECT team_id, bot_id, role FROM team_members JOIN bots ON bots.id = bot_id
        WHERE team_id = ANY($1) ORDER BY bots.name",
        team_ids
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_role(db: &Db, team_id: Uuid, bot_id: Uuid) -> Result<Option<String>> {
    let query =
        query_scalar!("SELECT role FROM team_members WHERE team_id = $1 AND bot_id = $2", team_id, bot_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_members(db: &Db, team_id: Uuid, bot_ids: &[Uuid], roles: &[String]) -> Result {
    let query = query!(
        "INSERT INTO team_members (team_id, bot_id, role)
        SELECT $1, member.bot_id, member.role FROM unnest($2::uuid[], $3::text[]) AS member (bot_id, role)
        ON CONFLICT (team_id, bot_id) DO UPDATE SET role = excluded.role",
        team_id,
        bot_ids,
        roles
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_members(db: &Db, team_id: Uuid, bot_ids: &[Uuid]) -> Result {
    let query = query!("DELETE FROM team_members WHERE team_id = $1 AND bot_id = ANY($2)", team_id, bot_ids);
    query.execute(db).await?;
    Ok(())
}
