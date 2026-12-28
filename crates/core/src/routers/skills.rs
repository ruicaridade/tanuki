use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Request};
use tanuki::http::{
    CurrentUser, EditableBot, HeaderMap, Json, Path, Query, Router, StatusCode, UsableBot, get, header,
    read_body, read_body_within,
};
use tanuki::prelude::*;
use tanuki::schema::skill::{
    BotSkillDetail, SkillFileDetail, SkillFileUpdate, SkillGroup, SkillName, SkillPath,
};
use tanuki::skills::{FILE_LIMIT, SKILL_FILE, SkillError};

use crate::models::Skill;
use crate::services::bot_skill::{BotSkillService, read_text, require_text};
use crate::skill_files::ARCHIVE_LIMIT;

const ARCHIVE_DEADLINE: Duration = Duration::from_secs(120);

#[schema]
pub struct SkillFileQuery {
    pub path: SkillPath,
}

pub fn router() -> Router {
    let files = Router::new()
        .route("/bots/{name}/skills/{skill}/file", get(read_skill_file).put(update_skill_file))
        .layer(DefaultBodyLimit::max(ARCHIVE_LIMIT));

    Router::new()
        .route("/bots/{name}/inherited-skills", get(inherited_skills))
        .route("/bots/{name}/skills", get(list_skills))
        .route("/bots/{name}/skills/{skill}", get(get_skill).put(put_skill).delete(delete_skill))
        .merge(files)
}

async fn inherited_skills(
    bot: UsableBot,
    skills: Dep<BotSkillService>,
    db: Db,
) -> Result<Json<Vec<SkillGroup>>> {
    let groups = skills.inherited(&bot).await?;
    db.commit().await?;
    Ok(Json(groups))
}

async fn list_skills(
    bot: UsableBot,
    skills: Dep<BotSkillService>,
    db: Db,
) -> Result<Json<Vec<BotSkillDetail>>> {
    let found = skills.list(&bot).await?;
    db.commit().await?;
    Ok(Json(found.into_iter().map(Skill::detail).collect()))
}

async fn get_skill(
    bot: UsableBot,
    Path((_name, skill)): Path<(String, SkillName)>,
    skills: Dep<BotSkillService>,
    db: Db,
) -> Result<Json<BotSkillDetail>> {
    let found = skills.get(&bot, &skill).await?;
    db.commit().await?;
    Ok(Json(found.detail()))
}

async fn put_skill(
    bot: EditableBot,
    Path((_name, skill)): Path<(String, SkillName)>,
    user: CurrentUser,
    skills: Dep<BotSkillService>,
    db: Db,
    request: Request,
) -> Result<Json<BotSkillDetail>> {
    db.commit().await?;

    let saved = if is_markdown(request.headers()) {
        let manifest = read_body(request.into_body(), FILE_LIMIT).await?;
        skills.write_file(&bot, &skill, SKILL_FILE, &manifest, Some(user.id), None).await?
    } else {
        let archive = read_body_within(request.into_body(), ARCHIVE_LIMIT, ARCHIVE_DEADLINE).await?;
        skills.replace(&bot, &skill, archive, Some(user.id)).await?
    };

    db.commit().await?;
    Ok(Json(saved.detail()))
}

fn is_markdown(headers: &HeaderMap) -> bool {
    let sent = headers.get(header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).unwrap_or_default();
    let media_type = sent.split(';').next().unwrap_or_default().trim();
    media_type.eq_ignore_ascii_case("text/markdown")
}

async fn delete_skill(
    bot: EditableBot,
    Path((_name, skill)): Path<(String, SkillName)>,
    user: CurrentUser,
    skills: Dep<BotSkillService>,
    db: Db,
) -> Result<StatusCode> {
    skills.delete(&bot, &skill, Some(user.id)).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn read_skill_file(
    bot: EditableBot,
    Path((_name, skill)): Path<(String, SkillName)>,
    Query(SkillFileQuery { path }): Query<SkillFileQuery>,
    skills: Dep<BotSkillService>,
) -> Result<Json<SkillFileDetail>> {
    let file = skills.read_file(&bot, &skill, &path).await?;
    let text = read_text(&skill, &path, file.content)?;
    require_text(&skill, &path, &text)?;

    Ok(Json(SkillFileDetail { text, version: file.updated_at }))
}

async fn update_skill_file(
    bot: EditableBot,
    Path((_name, skill)): Path<(String, SkillName)>,
    Query(SkillFileQuery { path }): Query<SkillFileQuery>,
    user: CurrentUser,
    skills: Dep<BotSkillService>,
    db: Db,
    Json(changes): Json<SkillFileUpdate>,
) -> Result<Json<BotSkillDetail>> {
    let content = changes.text.as_bytes();

    if content.len() > FILE_LIMIT {
        return Err(SkillError::too_large("Skill files must be 5 MB or smaller.").into());
    }

    require_text(&skill, &path, &changes.text)?;
    let version = Some(changes.version);
    let saved = skills.write_file(&bot, &skill, &path, content, Some(user.id), version).await?;
    db.commit().await?;
    Ok(Json(saved.detail()))
}
