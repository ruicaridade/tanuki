use sqlx::types::Json;
use sqlx::{query, query_as};
use tanuki::Result;
use tanuki::db::{Db, storable_json};
use tanuki::protocol::runtime::HarnessKind;
use tanuki::schema::schema;
use tanuki::tool::ToolContext;
use uuid::Uuid;

#[schema]
pub struct SessionContext {
    #[serde(default)]
    pub runtime: Option<String>,
    #[schema(value_type = Option<String>)]
    pub harness: Option<HarnessKind>,
    pub payload: serde_json::Value,
}

pub struct BotSession {
    pub bot_id: Uuid,
    pub memory_actor_id: String,
    pub context: Option<Json<SessionContext>>,
}

pub async fn find_session(db: &Db, session_id: &str) -> Result<Option<BotSession>> {
    let query = query_as!(
        BotSession,
        r#"SELECT bot_id, memory_actor_id, context AS "context: _" FROM bot_sessions WHERE id = $1"#,
        session_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn create_session(db: &Db, context: &ToolContext) -> Result {
    let query = query!(
        "INSERT INTO bot_sessions (id, bot_id, memory_actor_id) VALUES ($1, $2, $3)",
        context.session_id,
        context.bot.id,
        context.memory_actor_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_session_actor(db: &Db, context: &ToolContext) -> Result {
    let query = query!(
        "UPDATE bot_sessions SET memory_actor_id = $2, updated_at = now() WHERE id = $1",
        context.session_id,
        context.memory_actor_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_session(db: &Db, session_id: &str) -> Result {
    query!("DELETE FROM bot_sessions WHERE id = $1", session_id).execute(db).await?;
    Ok(())
}

pub async fn update_session(db: &Db, session_id: &str, context: &SessionContext) -> Result {
    let query = query!(
        "UPDATE bot_sessions SET context = $2, updated_at = now() WHERE id = $1",
        session_id,
        storable_json(serde_json::to_value(context)?)
    );
    query.execute(db).await?;
    Ok(())
}
