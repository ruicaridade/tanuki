use tanuki::prelude::*;
use tanuki_workflows::find_author;

use crate::reports::Reports;
use crate::schema::{RepairHistory, RepairLookup};

pub struct MaintenanceTool {
    reports: Dep<Reports>,
}

#[tools("maintenance", external_write = false)]
impl MaintenanceTool {
    pub fn new(reports: Dep<Reports>) -> Self {
        Self { reports }
    }

    #[tool(
        "Read this bot's recent workflow repair outcomes, optionally for one workflow. \
        Only use them as historical evidence. Applied changes still need confirmation.",
        level = Edit
    )]
    async fn read_workflow_repairs(
        &self,
        context: &ToolContext,
        lookup: RepairLookup,
    ) -> Result<RepairHistory> {
        let author = find_author(context).await?;
        self.reports.history(&context.bot, &author, &context.memory_actor_id, lookup.workflow_id).await
    }
}
