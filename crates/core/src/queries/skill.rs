use sqlx::query_as;
use tanuki::Result;
use tanuki::db::Db;
use uuid::Uuid;

pub struct SkillContent {
    pub skill: String,
    pub path: String,
    pub content: Vec<u8>,
}

pub async fn list_skill_contents(db: &Db, bot_id: Uuid) -> Result<Vec<SkillContent>> {
    let query = query_as!(
        SkillContent,
        "SELECT bot_skills.name AS skill, file.path, file.content
        FROM bot_skill_files AS file JOIN bot_skills ON bot_skills.id = file.skill_id
        WHERE bot_skills.bot_id = $1",
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}
