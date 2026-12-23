use tanuki::http::{AdminUser, EditableBot, Json, OpenApiRouter, Query, routes};
use tanuki::plugin::integration::IntegrationError;
use tanuki::prelude::*;
use tanuki::queries::connection as connections;
use tanuki::services::ConnectionResolver;

use crate::NAME;
use crate::drive::Drive;
use crate::errors::NotConnected;
use crate::google::GoogleClients;
use crate::schema::{FolderFilter, GoogleDriveSearch, GoogleDriveSearchDetail};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(folders))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/folders",
    tag = "google_drive",
    params(("name" = String, Path), FolderFilter),
    responses((status = OK, body = GoogleDriveSearchDetail))
)]
async fn folders(
    _admin: AdminUser,
    bot: EditableBot,
    db: Db,
    connections: Dep<dyn ConnectionResolver>,
    clients: Dep<GoogleClients>,
    Query(filter): Query<FolderFilter>,
) -> Result<Json<GoogleDriveSearchDetail>> {
    let assigned = connections::find_bot_connection(&db, bot.id, NAME).await?;
    let assigned = assigned.ok_or_else(|| NotConnected { bot: bot.name.clone() })?;
    let connection = connections.resolve_assignment(NAME, &assigned.version()).await?;
    let drive = Drive::open(&clients, ActiveConnection::read(connection)?);

    let search = GoogleDriveSearch::folders(filter.search.trim().parse().ok());
    let found = drive.search(&search).await.map_err(|_| IntegrationError::Check)?;
    Ok(Json(found))
}
