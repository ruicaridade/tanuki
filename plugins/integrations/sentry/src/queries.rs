use sqlx::query_as;
use tanuki::models::BotConnection;
use tanuki::prelude::*;

pub async fn list_assignments(db: &Db, organization: &str) -> Result<Vec<BotConnection>> {
    let query = query_as!(
        BotConnection,
        r#"SELECT assigned.id, assigned.bot_id, assigned.plugin, assigned.settings AS "settings: _",
                assigned.assigned_by, assigned.updated_at, assigned.connection_id,
                connections.name AS connection_name, connections.credential AS connection_credential,
                connections.settings AS "connection_settings: _",
                connections.updated_at AS connection_updated_at
        FROM bot_connections AS assigned JOIN connections ON connections.id = assigned.connection_id
        WHERE assigned.plugin = 'sentry' AND connections.settings ->> 'organization' = $1"#,
        organization
    );
    Ok(query.fetch_all(db).await?)
}
