use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Request};
use tanuki::http::{
    CurrentUser, EditableBot, ErrorDetail, HeaderMap, InvalidDetail, Json, OpenApiRouter, Path, Query,
    StatusCode, UsableBot, header, read_body, read_body_within, routes,
};
use tanuki::prelude::*;
use tanuki::schema::skill::{
    BotSkillDetail, SkillFileDetail, SkillFileUpdate, SkillGroup, SkillName, SkillPath,
};
use tanuki::skills::{FILE_LIMIT, SKILL_FILE, SkillError};
use utoipa::IntoParams;

use crate::models::Skill;
use crate::services::bot::require_custom;
use crate::services::bot_skill::{BotSkillService, read_text, require_text};
use crate::skill_files::ARCHIVE_LIMIT;

const ARCHIVE_DEADLINE: Duration = Duration::from_secs(120);

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SkillFileQuery {
    pub path: SkillPath,
}

pub fn router() -> OpenApiRouter {
    let files = OpenApiRouter::new()
        .routes(routes!(read_skill_file, update_skill_file))
        .layer(DefaultBodyLimit::max(ARCHIVE_LIMIT));

    OpenApiRouter::new()
        .routes(routes!(inherited_skills))
        .routes(routes!(list_skills))
        .routes(routes!(get_skill, put_skill, delete_skill))
        .merge(files)
}

#[utoipa::path(
    get,
    path = "/bots/{name}/inherited-skills",
    tag = "bots",
    params(("name" = String, Path)),
    responses((status = OK, body = Vec<SkillGroup>), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn inherited_skills(
    bot: UsableBot,
    skills: Dep<BotSkillService>,
    db: Db,
) -> Result<Json<Vec<SkillGroup>>> {
    let groups = skills.inherited(&bot).await?;
    db.commit().await?;
    Ok(Json(groups))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/skills",
    tag = "bots",
    params(("name" = String, Path)),
    responses(
        (status = OK, body = Vec<BotSkillDetail>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn list_skills(
    bot: UsableBot,
    skills: Dep<BotSkillService>,
    db: Db,
) -> Result<Json<Vec<BotSkillDetail>>> {
    let found = skills.list(&bot).await?;
    db.commit().await?;
    Ok(Json(found.into_iter().map(Skill::detail).collect()))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/skills/{skill}",
    tag = "bots",
    params(("name" = String, Path), ("skill" = SkillName, Path)),
    responses(
        (status = OK, body = BotSkillDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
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

#[utoipa::path(
    put,
    path = "/bots/{name}/skills/{skill}",
    tag = "bots",
    params(("name" = String, Path), ("skill" = SkillName, Path)),
    request_body(content((Vec<u8> = "application/zip"), (String = "text/markdown"))),
    responses(
        (status = OK, body = BotSkillDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = PAYLOAD_TOO_LARGE, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = ErrorDetail),
    )
)]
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

#[utoipa::path(
    delete,
    path = "/bots/{name}/skills/{skill}",
    tag = "bots",
    params(("name" = String, Path), ("skill" = SkillName, Path)),
    responses(
        (status = NO_CONTENT),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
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

#[utoipa::path(
    get,
    path = "/bots/{name}/skills/{skill}/file",
    tag = "bots",
    params(("name" = String, Path), ("skill" = SkillName, Path), SkillFileQuery),
    responses((status = OK, body = SkillFileDetail), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn read_skill_file(
    bot: EditableBot,
    Path((_name, skill)): Path<(String, SkillName)>,
    Query(SkillFileQuery { path }): Query<SkillFileQuery>,
    skills: Dep<BotSkillService>,
) -> Result<Json<SkillFileDetail>> {
    require_custom(&bot)?;
    let file = skills.read_file(&bot, &skill, &path).await?;
    let text = read_text(&skill, &path, file.content)?;
    require_text(&skill, &path, &text)?;

    Ok(Json(SkillFileDetail { text, version: file.updated_at }))
}

#[utoipa::path(
    put,
    path = "/bots/{name}/skills/{skill}/file",
    tag = "bots",
    params(("name" = String, Path), ("skill" = SkillName, Path), SkillFileQuery),
    request_body = SkillFileUpdate,
    responses(
        (status = OK, body = BotSkillDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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
