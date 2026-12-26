use sqlx::{query, query_as};
use tanuki::prelude::*;

use crate::schema::{NoteCreate, NoteDetail};

const LISTED: i64 = 50;

pub async fn create_note(db: &Db, id: Uuid, bot_id: Uuid, draft: &NoteCreate) -> Result<NoteDetail> {
    let query = query_as!(
        NoteDetail,
        "INSERT INTO notes (id, bot_id, text) VALUES ($1, $2, $3) RETURNING id, text, created_at",
        id,
        bot_id,
        draft.text.as_str()
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_notes(db: &Db, bot_id: Uuid) -> Result<Vec<NoteDetail>> {
    let query = query_as!(
        NoteDetail,
        "SELECT id, text, created_at FROM notes WHERE bot_id = $1 ORDER BY created_at DESC LIMIT $2",
        bot_id,
        LISTED
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn delete_notes(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM notes WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}
