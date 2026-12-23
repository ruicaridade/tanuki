use tanuki::prelude::*;

use crate::schema::{MemoryQuery, TranscriptExcerpt, TranscriptMatch, TranscriptRead, TranscriptSearch};
use crate::service::MemoryService;
use crate::snapshot::{MemoryDescription, MemoryResult};

pub struct MemoryTool {
    memory: Dep<MemoryService>,
}

#[tools("memory", external_write = false)]
impl MemoryTool {
    pub fn new(memory: Dep<MemoryService>) -> Self {
        Self { memory }
    }

    #[tool("Inspect the SQLite tables, columns and relationships available in your memory.")]
    async fn describe_memory(&self) -> Result<MemoryDescription> {
        Ok(MemoryDescription::default())
    }

    #[tool(
        "Run one read-only SQLite SELECT over your visible messages and reaction history. \
        Use describe_memory for the schema. Optional filters scope the messages before SQL runs."
    )]
    async fn query_memory(&self, context: &ToolContext, query: MemoryQuery) -> Result<MemoryResult> {
        self.memory.query(context, query).await
    }

    #[tool(
        "Search transcripts by keyword or exact emoji name. Returns up to five recent reaction changes \
        per message, and said_by tells a person's words from a bot's. Use read_conversation for \
        surrounding context. Try fewer words if nothing matches."
    )]
    async fn search_memory(
        &self,
        context: &ToolContext,
        search: TranscriptSearch,
    ) -> Result<Vec<TranscriptMatch>> {
        self.memory.search(context, search).await
    }

    #[tool(
        "Read a stretch of one of your past conversations word for word, from a position onwards. \
        Public conversations leave out what tools returned. \
        Positions start at 0; total says how many messages the conversation has."
    )]
    async fn read_conversation(
        &self,
        context: &ToolContext,
        target: TranscriptRead,
    ) -> Result<TranscriptExcerpt> {
        self.memory.read(context, target).await
    }
}
