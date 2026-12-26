use tanuki::prelude::*;

use crate::queries;
use crate::schema::{NoteCreate, NoteDetail};

pub struct NotesTool {
    db: Db,
}

#[tools("notes", external_write = false)]
impl NotesTool {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    #[tool("Keep a note. Everyone who may use you can read it on your profile.")]
    async fn take_note(&self, context: &ToolContext, draft: NoteCreate) -> Result<NoteDetail> {
        queries::create_note(&self.db, Uuid::now_v7(), context.bot.id, &draft).await
    }

    #[tool("List your latest notes.", read_only)]
    async fn list_notes(&self, context: &ToolContext) -> Result<Vec<NoteDetail>> {
        queries::list_notes(&self.db, context.bot.id).await
    }
}
