use tanuki::http::{CurrentUser, ErrorDetail, InvalidDetail, Json, OpenApiRouter, Path, StatusCode, routes};
use tanuki::prelude::*;
use tanuki::schema::bot::{BotCreate, BotDetail};
use tanuki::schema::template::{BotTemplateDetail, BotTemplateListItem, BotTemplateName};

use crate::services::template::TemplateService;
use crate::templates::Templates;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list_templates))
        .routes(routes!(read_template))
        .routes(routes!(create_bot_from_template))
}

#[utoipa::path(
    get,
    path = "/bot-templates",
    tag = "bots",
    responses((status = OK, body = Vec<BotTemplateListItem>), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn list_templates(
    _user: CurrentUser,
    templates: Dep<Templates>,
    db: Db,
) -> Result<Json<Vec<BotTemplateListItem>>> {
    db.commit().await?;
    Ok(Json(templates.list()))
}

#[utoipa::path(
    get,
    path = "/bot-templates/{template}",
    tag = "bots",
    params(("template" = BotTemplateName, Path)),
    responses(
        (status = OK, body = BotTemplateDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn read_template(
    _user: CurrentUser,
    Path(template): Path<BotTemplateName>,
    templates: Dep<Templates>,
    db: Db,
) -> Result<Json<BotTemplateDetail>> {
    db.commit().await?;
    Ok(Json(templates.get(&template)?.detail()?))
}

#[utoipa::path(
    post,
    path = "/bot-templates/{template}/bots",
    tag = "bots",
    params(("template" = BotTemplateName, Path)),
    request_body = BotCreate,
    responses(
        (status = CREATED, body = BotDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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
