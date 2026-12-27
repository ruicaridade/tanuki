use tanuki::prelude::*;

use crate::services::status::{StatusDetail, StatusService, StatusUpdate};

#[derive(Service)]
pub struct StatusTool {
    statuses: Dep<StatusService>,
}

#[tools(external_write = false)]
impl StatusTool {
    #[tool(
        "Set your status, the one line people see next to your name on their home page. Set it when you start \
        work that takes more than a minute or two, and again before you end your turn, to say what came out \
        of it or what you're waiting for. It replaces the last one. Skip it for quick answers and small talk. \
        Everyone who can see this conversation can read it, and it answers nobody, so still send your \
        messages."
    )]
    async fn set_status(&self, context: &ToolContext, status: StatusUpdate) -> Result<StatusDetail> {
        self.statuses.change(context, status).await
    }
}
