use sqlx::query_scalar;
use tanuki::prelude::*;

pub async fn list_connections_of_app(db: &Db, client_id: &str, excluding: Uuid) -> Result<Vec<String>> {
    let query = query_scalar!(
        "SELECT name FROM connections
        WHERE plugin = 'linear' AND settings ->> 'client_id' = $1 AND id != $2 ORDER BY name",
        client_id,
        excluding
    );
    Ok(query.fetch_all(db).await?)
}
