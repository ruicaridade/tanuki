use tanuki::http::{CurrentUser, Json, Path, Router, StatusCode, get, post};
use tanuki::prelude::*;
use tanuki::schema::bot::{BotCreate, BotDetail};
use tanuki::schema::template::{BotTemplateDetail, BotTemplateListItem, BotTemplateName};

use crate::services::template::TemplateService;
use crate::templates::Templates;

pub fn router() -> Router {
    Router::new()
        .route("/bot-templates", get(list_templates))
        .route("/bot-templates/{template}", get(read_template))
        .route("/bot-templates/{template}/bots", post(create_bot_from_template))
}

async fn list_templates(
    _user: CurrentUser,
    templates: Dep<Templates>,
    db: Db,
) -> Result<Json<Vec<BotTemplateListItem>>> {
    db.commit().await?;
    Ok(Json(templates.list()))
}

async fn read_template(
    _user: CurrentUser,
    Path(template): Path<BotTemplateName>,
    templates: Dep<Templates>,
    db: Db,
) -> Result<Json<BotTemplateDetail>> {
    db.commit().await?;
    Ok(Json(templates.get(&template)?.detail()?))
}

async fn create_bot_from_template(
    user: CurrentUser,
    Path(template): Path<BotTemplateName>,
    templates: Dep<TemplateService>,
    db: Db,
    Json(draft): Json<BotCreate>,
) -> Result<(StatusCode, Json<BotDetail>)> {
    let bot = templates.create(&template, draft, user.id).await?;
    db.commit().await?;
    Ok((StatusCode::CREATED, Json(bot.detail())))
}
