use tanuki::prelude::*;
use tanuki::queries::connection as connections;

use crate::queries;
use crate::schema::LinearSettings;

pub async fn writable(db: &Db, settings: &LinearSettings, connection_id: Uuid) -> Result<bool> {
    if settings.read_only {
        return Ok(false);
    }

    let sharing = queries::list_connections_of_app(db, &settings.client_id, connection_id).await?;
    Ok(sharing.is_empty() && connections::list_connected_bot_names(db, connection_id).await?.len() == 1)
}
