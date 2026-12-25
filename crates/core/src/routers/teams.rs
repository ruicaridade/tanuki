use tanuki::http::{
    CurrentUser, ErrorDetail, InvalidDetail, Json, OpenApiRouter, Path, Query, StatusCode, routes,
};
use tanuki::prelude::*;

use crate::services::team::{TeamCreate, TeamDetail, TeamEditor, TeamPatch, TeamService};
use crate::services::team_thread::{
    TeamMessageCreate, TeamMessageDetail, TeamThreadDetail, TeamThreadFilter, TeamThreadListItem,
    TeamThreadService,
};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list_teams, create_team))
        .routes(routes!(update_team, delete_team))
        .routes(routes!(list_joined_threads))
        .routes(routes!(list_threads))
        .routes(routes!(read_thread))
        .routes(routes!(send_message))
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

#[utoipa::path(
    get,
    path = "/team-threads",
    tag = "teams",
    responses((status = OK, body = Vec<TeamThreadListItem>), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn list_joined_threads(
    user: CurrentUser,
    threads: Dep<TeamThreadService>,
) -> Result<Json<Vec<TeamThreadListItem>>> {
    Ok(Json(threads.list_joined(&user).await?))
}

#[utoipa::path(
    get,
    path = "/teams/{name}/threads",
    tag = "teams",
    params(("name" = String, Path), TeamThreadFilter),
    responses(
        (status = OK, body = Vec<TeamThreadListItem>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn list_threads(
    Path(name): Path<String>,
    user: CurrentUser,
    threads: Dep<TeamThreadService>,
    Query(filter): Query<TeamThreadFilter>,
) -> Result<Json<Vec<TeamThreadListItem>>> {
    Ok(Json(threads.list(&name, filter.before, &user).await?))
}

#[utoipa::path(
    get,
    path = "/teams/{name}/threads/{thread_id}",
    tag = "teams",
    params(("name" = String, Path), ("thread_id" = Uuid, Path), TeamThreadFilter),
    responses(
        (status = OK, body = TeamThreadDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn read_thread(
    Path((name, thread_id)): Path<(String, Uuid)>,
    user: CurrentUser,
    threads: Dep<TeamThreadService>,
    Query(filter): Query<TeamThreadFilter>,
) -> Result<Json<TeamThreadDetail>> {
    Ok(Json(threads.read(&name, thread_id, filter.before, &user).await?))
}

#[utoipa::path(
    post,
    path = "/teams/{name}/threads/{thread_id}/messages",
    tag = "teams",
    params(("name" = String, Path), ("thread_id" = Uuid, Path)),
    request_body = TeamMessageCreate,
    responses(
        (status = ACCEPTED, body = TeamMessageDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn send_message(
    Path((name, thread_id)): Path<(String, Uuid)>,
    user: CurrentUser,
    threads: Dep<TeamThreadService>,
    db: Db,
    Json(message): Json<TeamMessageCreate>,
) -> Result<(StatusCode, Json<TeamMessageDetail>)> {
    let sent = threads.send(&name, thread_id, &message.text, &user).await?;
    db.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(sent)))
}
