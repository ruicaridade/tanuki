use tanuki::http::{CurrentUser, ErrorDetail, InvalidDetail, Json, OpenApiRouter, Path, StatusCode, routes};
use tanuki::prelude::*;

use crate::services::team::{TeamCreate, TeamDetail, TeamEditor, TeamPatch, TeamService};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(list_teams, create_team)).routes(routes!(update_team, delete_team))
}

#[utoipa::path(
    get,
    path = "/teams",
    tag = "teams",
    responses((status = OK, body = Vec<TeamDetail>), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn list_teams(user: CurrentUser, teams: Dep<TeamService>, db: Db) -> Result<Json<Vec<TeamDetail>>> {
    let found = teams.list(&TeamEditor::from(&*user)).await?;
    db.commit().await?;
    Ok(Json(found))
}

#[utoipa::path(
    post,
    path = "/teams",
    tag = "teams",
    request_body = TeamCreate,
    responses(
        (status = CREATED, body = TeamDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn create_team(
    user: CurrentUser,
    teams: Dep<TeamService>,
    db: Db,
    Json(draft): Json<TeamCreate>,
) -> Result<(StatusCode, Json<TeamDetail>)> {
    let team = teams.create(draft, &TeamEditor::from(&*user)).await?;
    db.commit().await?;
    Ok((StatusCode::CREATED, Json(team)))
}

#[utoipa::path(
    patch,
    path = "/teams/{name}",
    tag = "teams",
    params(("name" = String, Path)),
    request_body = TeamPatch,
    responses(
        (status = OK, body = TeamDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn update_team(
    Path(name): Path<String>,
    user: CurrentUser,
    teams: Dep<TeamService>,
    db: Db,
    Json(changes): Json<TeamPatch>,
) -> Result<Json<TeamDetail>> {
    let team = teams.update(&name, changes, &TeamEditor::from(&*user)).await?;
    db.commit().await?;
    Ok(Json(team))
}

#[utoipa::path(
    delete,
    path = "/teams/{name}",
    tag = "teams",
    params(("name" = String, Path)),
    responses(
        (status = NO_CONTENT),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn delete_team(
    Path(name): Path<String>,
    user: CurrentUser,
    teams: Dep<TeamService>,
    db: Db,
) -> Result<StatusCode> {
    teams.delete(&name, &TeamEditor::from(&*user)).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
