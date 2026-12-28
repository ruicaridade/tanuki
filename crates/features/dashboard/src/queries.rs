use std::collections::HashMap;

use sqlx::query;
use tanuki::prelude::*;

pub async fn list_connections(
    db: &Db,
    bots: &[Uuid],
    integrations: &[String],
) -> Result<HashMap<Uuid, Vec<String>>> {
    let query = query!(
        r#"SELECT bot_id, array_agg(plugin ORDER BY plugin) AS "plugins!" FROM bot_connections
        WHERE bot_id = ANY($1) AND plugin = ANY($2)
        GROUP BY bot_id"#,
        bots,
        integrations
    );
    let found = query.fetch_all(db).await?;
    Ok(found.into_iter().map(|row| (row.bot_id, row.plugins)).collect())
}
