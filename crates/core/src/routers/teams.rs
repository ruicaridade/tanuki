use tanuki::http::{CurrentUser, Json, Path, Query, Router, StatusCode, get, patch, post};
use tanuki::prelude::*;

use crate::services::team::{TeamCreate, TeamDetail, TeamEditor, TeamPatch, TeamService};
use crate::services::team_thread::{
    TeamMessageCreate, TeamMessageDetail, TeamThreadDetail, TeamThreadFilter, TeamThreadListItem,
    TeamThreadService,
};

pub fn router() -> Router {
    Router::new()
        .route("/teams", get(list_teams).post(create_team))
        .route("/teams/{name}", patch(update_team).delete(delete_team))
        .route("/team-threads", get(list_joined_threads))
        .route("/teams/{name}/threads", get(list_threads))
        .route("/teams/{name}/threads/{thread_id}", get(read_thread))
        .route("/teams/{name}/threads/{thread_id}/messages", post(send_message))
}

async fn list_teams(user: CurrentUser, teams: Dep<TeamService>, db: Db) -> Result<Json<Vec<TeamDetail>>> {
    let found = teams.list(&TeamEditor::from(&*user)).await?;
    db.commit().await?;
    Ok(Json(found))
}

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

async fn list_joined_threads(
    user: CurrentUser,
    threads: Dep<TeamThreadService>,
) -> Result<Json<Vec<TeamThreadListItem>>> {
    Ok(Json(threads.list_joined(&user).await?))
}

async fn list_threads(
    Path(name): Path<String>,
    user: CurrentUser,
    threads: Dep<TeamThreadService>,
    Query(filter): Query<TeamThreadFilter>,
) -> Result<Json<Vec<TeamThreadListItem>>> {
    Ok(Json(threads.list(&name, filter.before, &user).await?))
}

async fn read_thread(
    Path((name, thread_id)): Path<(String, Uuid)>,
    user: CurrentUser,
    threads: Dep<TeamThreadService>,
    Query(filter): Query<TeamThreadFilter>,
) -> Result<Json<TeamThreadDetail>> {
    Ok(Json(threads.read(&name, thread_id, filter.before, &user).await?))
}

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
